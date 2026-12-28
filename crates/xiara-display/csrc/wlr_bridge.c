#define _POSIX_C_SOURCE 200809L

#include "wlr_bridge.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/netlink.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#include <drm_fourcc.h>
#include <pixman.h>
#include <wayland-server-core.h>
#include <wlr/backend.h>
#include <wlr/backend/drm.h>
#include <wlr/backend/wayland.h>
#include <xf86drm.h>
#include <xf86drmMode.h>
#include <wlr/render/allocator.h>
#include <wlr/render/pass.h>
#include <wlr/render/wlr_renderer.h>
#include <wlr/render/wlr_texture.h>
#include <wlr/types/wlr_compositor.h>
#include <wlr/types/wlr_data_device.h>
#include <wlr/types/wlr_input_device.h>
#include <wlr/interfaces/wlr_keyboard.h>
#include <wlr/types/wlr_keyboard.h>
#include <wlr/types/wlr_output.h>
#include <wlr/types/wlr_output_layout.h>
#include <wlr/types/wlr_pointer.h>
#include <wlr/types/wlr_seat.h>
#include <wlr/types/wlr_subcompositor.h>
#include <wlr/types/wlr_xdg_decoration_v1.h>
#include <wlr/types/wlr_xdg_shell.h>
#include <wlr/util/log.h>
#include <xkbcommon/xkbcommon.h>

struct xiara_server {
    struct wl_display *wl_display;
    struct wlr_backend *backend;
    struct wlr_renderer *renderer;
    struct wlr_allocator *allocator;

    struct wlr_output_layout *output_layout;
    struct wlr_compositor *compositor;
    struct wlr_subcompositor *subcompositor;
    struct wlr_xdg_shell *xdg_shell;
    struct wlr_xdg_decoration_manager_v1 *xdg_decoration;
    struct wlr_seat *seat;
    struct wlr_keyboard *active_keyboard;

    struct wl_list outputs;
    struct wl_list evdev_devs;
    struct wl_list toplevels;
    struct wl_list popups;

    uint32_t next_client_id;
    uint32_t focused_client_id;
    struct wlr_surface *pointer_focus_surface;

    struct wlr_texture *ui_tex;
    uint32_t ui_tex_w;
    uint32_t ui_tex_h;
    bool client_damage;

    struct xkb_context *evdev_xkb_ctx;
    struct xkb_keymap *evdev_xkb_keymap;
    struct xkb_state *evdev_xkb_state;
    struct wlr_keyboard evdev_wlr_kb;
    bool evdev_wlr_kb_init;

    struct wl_listener new_output;
    struct wl_listener new_input;
    struct wl_listener new_xdg_toplevel;
    struct wl_listener new_xdg_popup;
    struct wl_listener new_decoration;

    void *user_data;
    xiara_frame_cb_t on_frame;
    xiara_input_cb_t on_input;
    xiara_client_cb_t on_client;

    bool has_committed_once;
    bool auto_resolution;
    int uevent_fd;
    struct wl_event_source *uevent_source;
    struct wl_event_source *auto_res_timer;
};

struct xiara_output {
    struct wl_list link;
    struct xiara_server *server;
    struct wlr_output *wlr_output;
    struct wl_listener frame;
    struct wl_listener request_state;
    struct wl_listener destroy;
    struct wl_event_source *idle_timer;
};

struct xiara_pointer {
    struct xiara_server *server;
    struct wlr_pointer *wlr_pointer;
    struct wl_listener motion;
    struct wl_listener motion_absolute;
    struct wl_listener button;
    struct wl_listener axis;
    struct wl_listener destroy;
};

struct xiara_keyboard {
    struct xiara_server *server;
    struct wlr_keyboard *wlr_keyboard;
    struct wl_listener key;
    struct wl_listener modifiers;
    struct wl_listener destroy;
};

struct xiara_decoration;

struct xiara_toplevel {
    struct wl_list link;
    struct xiara_server *server;
    struct wlr_xdg_toplevel *toplevel;
    struct wlr_xdg_toplevel_decoration_v1 *decoration;
    struct xiara_decoration *dec_wrapper;
    uint32_t client_id;
    bool mapped;
    int32_t last_w;
    int32_t last_h;
    struct wl_listener map;
    struct wl_listener unmap;
    struct wl_listener commit;
    struct wl_listener destroy;
    struct wl_listener set_title;
};

struct xiara_decoration {
    struct xiara_server *server;
    struct wlr_xdg_toplevel_decoration_v1 *dec;
    struct xiara_toplevel *tl;
    struct wl_listener request_mode;
    struct wl_listener destroy;
};

struct xiara_popup {
    struct wl_list link;
    struct xiara_server *server;
    struct wlr_xdg_popup *popup;
    struct wl_listener commit;
    struct wl_listener destroy;
};

static uint32_t now_msec(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint32_t)(ts.tv_sec * 1000LL + ts.tv_nsec / 1000000LL);
}

static void schedule_all_outputs(struct xiara_server *server) {
    struct xiara_output *output;
    wl_list_for_each(output, &server->outputs, link) {
        wlr_output_schedule_frame(output->wlr_output);
    }
}

static struct xiara_toplevel *find_toplevel(struct xiara_server *server, uint32_t client_id) {
    struct xiara_toplevel *tl;
    wl_list_for_each(tl, &server->toplevels, link) {
        if (tl->client_id == client_id) {
            return tl;
        }
    }
    return NULL;
}

static int output_idle_timer_cb(void *data) {
    struct xiara_output *output = data;
    wlr_output_schedule_frame(output->wlr_output);
    return 0;
}

static void fill_standard_drm_mode(drmModeModeInfo *m, int32_t w, int32_t h, int32_t hz) {
    memset(m, 0, sizeof(*m));
    int32_t hfp = (w >= 1920) ? 88 : (w >= 1280 ? 48 : 40);
    int32_t hsync = (w >= 1920) ? 44 : 96;
    int32_t hbp = (w >= 1920) ? 148 : 80;
    int32_t vfp = 4;
    int32_t vsync = 5;
    int32_t vbp = (h >= 1080) ? 36 : 20;

    m->hdisplay = (uint16_t)w;
    m->hsync_start = (uint16_t)(w + hfp);
    m->hsync_end = (uint16_t)(w + hfp + hsync);
    m->htotal = (uint16_t)(w + hfp + hsync + hbp);
    m->vdisplay = (uint16_t)h;
    m->vsync_start = (uint16_t)(h + vfp);
    m->vsync_end = (uint16_t)(h + vfp + vsync);
    m->vtotal = (uint16_t)(h + vfp + vsync + vbp);
    m->vrefresh = (uint32_t)hz;
    m->clock = (uint32_t)(((int64_t)m->htotal * (int64_t)m->vtotal * hz) / 1000);
    m->flags = DRM_MODE_FLAG_NHSYNC | DRM_MODE_FLAG_PVSYNC;
    m->type = DRM_MODE_TYPE_USERDEF;
    snprintf(m->name, DRM_DISPLAY_MODE_LEN, "%dx%d", w, h);
}

static bool apply_output_resolution(struct xiara_server *server, int32_t req_w, int32_t req_h) {
    bool is_auto = (req_w <= 0 || req_h <= 0);
    server->auto_resolution = is_auto;
    bool any_changed = false;

    struct xiara_output *output;
    wl_list_for_each(output, &server->outputs, link) {
        struct wlr_output *wlr_output = output->wlr_output;
        struct wlr_output_state state;
        wlr_output_state_init(&state);
        wlr_output_state_set_enabled(&state, true);
        bool set = false;
        int32_t target_w = req_w;
        int32_t target_h = req_h;

        if (is_auto) {
            bool drm_probed = false;
            drmModeModeInfo pref_copy;
            memset(&pref_copy, 0, sizeof(pref_copy));

            if (wlr_output_is_drm(wlr_output)) {
                int fd = wlr_backend_get_drm_fd(wlr_output->backend); /* master fd, owned by wlroots: DO NOT close */
                bool close_fd = false;
                if (fd < 0) {
                    fd = wlr_drm_backend_get_non_master_fd(wlr_output->backend);
                    close_fd = (fd >= 0);
                }
                if (fd >= 0) {
                    uint32_t conn_id = wlr_drm_connector_get_id(wlr_output);
                    drmModeConnector *conn = drmModeGetConnector(fd, conn_id);
                    if (conn != NULL && conn->count_modes > 0) {
                        drmModeModeInfo *pref = &conn->modes[0];
                        for (int i = 0; i < conn->count_modes; i++) {
                            if ((conn->modes[i].type & DRM_MODE_TYPE_PREFERRED) != 0) {
                                pref = &conn->modes[i];
                                break;
                            }
                        }
                        pref_copy = *pref;
                        target_w = pref_copy.hdisplay;
                        target_h = pref_copy.vdisplay;
                        drm_probed = (target_w > 0 && target_h > 0);
                    }
                    if (conn != NULL) {
                        drmModeFreeConnector(conn);
                    }
                    if (close_fd) {
                        close(fd);
                    }
                }
            }

            if (drm_probed) {
                if (target_w == wlr_output->width && target_h == wlr_output->height) {
                    wlr_output_state_finish(&state);
                    continue;
                }
                printf("[xiara-display] auto: preferred mode now %dx%d (was %dx%d)\n",
                    target_w, target_h, wlr_output->width, wlr_output->height);
                fflush(stdout);
                pref_copy.type = DRM_MODE_TYPE_USERDEF;
                struct wlr_output_mode *chosen = wlr_drm_connector_add_mode(wlr_output, &pref_copy);
                if (chosen == NULL) {
                    struct wlr_output_mode *mode;
                    wl_list_for_each(mode, &wlr_output->modes, link) {
                        if (mode->width == target_w && mode->height == target_h) {
                            if (chosen == NULL || mode->refresh > chosen->refresh) {
                                chosen = mode;
                            }
                        }
                    }
                }
                if (chosen == NULL) {
                    drmModeModeInfo custom;
                    fill_standard_drm_mode(&custom, target_w, target_h, 60);
                    chosen = wlr_drm_connector_add_mode(wlr_output, &custom);
                }
                if (chosen != NULL) {
                    wlr_output_state_set_mode(&state, chosen);
                    set = true;
                } else {
                    wlr_output_state_set_custom_mode(&state, target_w, target_h, 0);
                    set = true;
                }
            } else {
                struct wlr_output_mode *pm = wlr_output_preferred_mode(wlr_output);
                if (pm != NULL && (pm->width != wlr_output->width || pm->height != wlr_output->height)) {
                    wlr_output_state_set_mode(&state, pm);
                    target_w = pm->width;
                    target_h = pm->height;
                    set = true;
                }
            }
        } else {
            struct wlr_output_mode *best = NULL;
            struct wlr_output_mode *mode;
            wl_list_for_each(mode, &wlr_output->modes, link) {
                if (mode->width == req_w && mode->height == req_h) {
                    if (best == NULL || mode->refresh > best->refresh) {
                        best = mode;
                    }
                }
            }
            if (best != NULL) {
                wlr_output_state_set_mode(&state, best);
                set = true;
            } else if (wlr_output_is_drm(wlr_output)) {
                drmModeModeInfo custom;
                fill_standard_drm_mode(&custom, req_w, req_h, 60);
                struct wlr_output_mode *added = wlr_drm_connector_add_mode(wlr_output, &custom);
                if (added != NULL) {
                    wlr_output_state_set_mode(&state, added);
                    set = true;
                } else {
                    wlr_output_state_set_custom_mode(&state, req_w, req_h, 0);
                    set = true;
                }
            } else {
                wlr_output_state_set_custom_mode(&state, req_w, req_h, 0);
                set = true;
            }
        }

        if (set) {
            if (wlr_output_commit_state(wlr_output, &state)) {
                if (server->ui_tex != NULL) {
                    wlr_texture_destroy(server->ui_tex);
                    server->ui_tex = NULL;
                }
                server->has_committed_once = false;
                wlr_output_schedule_frame(wlr_output);
                any_changed = true;
                printf("[xiara-display] resolution switched to %dx%d (auto=%d)\n",
                    wlr_output->width, wlr_output->height, is_auto ? 1 : 0);
                fflush(stdout);
            } else {
                fprintf(stderr, "[xiara-display] failed to commit resolution %dx%d (auto=%d)\n",
                    target_w, target_h, is_auto ? 1 : 0);
            }
        }
        wlr_output_state_finish(&state);
    }
    return any_changed;
}

static int uevent_readable_cb(int fd, uint32_t mask, void *data) {
    (void)mask;
    struct xiara_server *server = data;
    char buf[4096];
    bool is_drm_hotplug = false;
    for (;;) {
        ssize_t n = recv(fd, buf, sizeof(buf) - 1, 0);
        if (n <= 0) {
            break;
        }
        buf[n] = '\0';
        for (ssize_t i = 0; i < n; ) {
            const char *tok = buf + i;
            if (strcmp(tok, "SUBSYSTEM=drm") == 0 || strcmp(tok, "HOTPLUG=1") == 0) {
                is_drm_hotplug = true;
            }
            i += (ssize_t)strlen(tok) + 1;
        }
    }
    if (is_drm_hotplug && server->auto_resolution) {
        apply_output_resolution(server, 0, 0);
        if (server->auto_res_timer != NULL) {
            wl_event_source_timer_update(server->auto_res_timer, 100);
        }
    }
    return 0;
}

static int auto_res_timer_cb(void *data) {
    struct xiara_server *server = data;
    if (server->auto_resolution) {
        apply_output_resolution(server, 0, 0);
    }
    if (server->auto_res_timer != NULL) {
        wl_event_source_timer_update(server->auto_res_timer, 350);
    }
    return 0;
}

static void output_request_state(struct wl_listener *listener, void *data) {
    struct xiara_output *output = wl_container_of(listener, output, request_state);
    struct xiara_server *server = output->server;
    const struct wlr_output_event_request_state *event = data;
    int32_t old_w = output->wlr_output->width;
    int32_t old_h = output->wlr_output->height;
    if (!wlr_output_commit_state(output->wlr_output, event->state)) {
        fprintf(stderr, "[xiara-display] request_state commit failed\n");
    } else if (output->wlr_output->width != old_w || output->wlr_output->height != old_h) {
        if (server->ui_tex != NULL) {
            wlr_texture_destroy(server->ui_tex);
            server->ui_tex = NULL;
        }
        server->has_committed_once = false;
        printf("[xiara-display] output resized to %dx%d\n",
            output->wlr_output->width, output->wlr_output->height);
        fflush(stdout);
    }
    wlr_output_schedule_frame(output->wlr_output);
}

static void output_destroy(struct wl_listener *listener, void *data) {
    struct xiara_output *output = wl_container_of(listener, output, destroy);
    if (output->idle_timer != NULL) {
        wl_event_source_remove(output->idle_timer);
        output->idle_timer = NULL;
    }
    wl_list_remove(&output->link);
    wl_list_remove(&output->frame.link);
    wl_list_remove(&output->request_state.link);
    wl_list_remove(&output->destroy.link);
    free(output);
}

struct render_client_ctx {
    struct wlr_render_pass *pass;
    struct wlr_box geom;
    int32_t dst_x;
    int32_t dst_y;
    const pixman_region32_t *clip;
    struct timespec now;
};

static void render_surface_iter(struct wlr_surface *surface, int sx, int sy, void *data) {
    struct render_client_ctx *ctx = data;
    struct wlr_texture *tex = wlr_surface_get_texture(surface);
    if (tex != NULL) {
        struct wlr_render_texture_options opts = {
            .texture = tex,
            .dst_box = {
                .x = ctx->dst_x - ctx->geom.x + sx,
                .y = ctx->dst_y - ctx->geom.y + sy,
                .width = surface->current.width,
                .height = surface->current.height,
            },
            .clip = ctx->clip,
            .blend_mode = WLR_RENDER_BLEND_MODE_PREMULTIPLIED,
        };
        wlr_render_pass_add_texture(ctx->pass, &opts);
    }
    wlr_surface_send_frame_done(surface, &ctx->now);
}

static void output_frame(struct wl_listener *listener, void *data) {
    struct xiara_output *output = wl_container_of(listener, output, frame);
    struct xiara_server *server = output->server;
    struct wlr_output *wlr_output = output->wlr_output;

    uint32_t width = (uint32_t)wlr_output->width;
    uint32_t height = (uint32_t)wlr_output->height;
    if (width == 0 || height == 0) {
        wlr_output_schedule_frame(wlr_output);
        return;
    }

    xiara_frame_out_t out;
    memset(&out, 0, sizeof(out));
    server->on_frame(server->user_data, width, height, &out);

    bool ui_updated = (out.pixels != NULL && out.dirty_count > 0);
    if (ui_updated) {
        if (server->ui_tex != NULL) {
            wlr_texture_destroy(server->ui_tex);
            server->ui_tex = NULL;
        }
        server->ui_tex = wlr_texture_from_pixels(
            server->renderer,
            DRM_FORMAT_ABGR8888,
            width * 4,
            width,
            height,
            out.pixels
        );
        server->ui_tex_w = width;
        server->ui_tex_h = height;
    }

    bool should_commit = server->ui_tex != NULL
        && (ui_updated || server->client_damage || !server->has_committed_once);

    if (should_commit) {
        struct wlr_output_state state;
        wlr_output_state_init(&state);

        struct wlr_render_pass *pass = wlr_output_begin_render_pass(wlr_output, &state, NULL);
        if (pass != NULL) {
            /* 1. Blit XiaraUI's Vulkan-processed opaque framebuffer. */
            struct wlr_render_texture_options ui_opts = {
                .texture = server->ui_tex,
                .dst_box = {
                    .x = 0,
                    .y = 0,
                    .width = (int)server->ui_tex_w,
                    .height = (int)server->ui_tex_h,
                },
                .blend_mode = WLR_RENDER_BLEND_MODE_NONE,
            };
            wlr_render_pass_add_texture(pass, &ui_opts);

            /* 2. Composite visible Wayland xdg-shell client windows back-to-front, clipped to occluders. */
            struct timespec now;
            clock_gettime(CLOCK_MONOTONIC, &now);
            for (uint32_t i = 0; i < out.client_count; i++) {
                const xiara_client_placement_t *p = &out.clients[i];
                struct xiara_toplevel *tl = find_toplevel(server, p->client_id);
                if (tl == NULL || !tl->mapped || tl->toplevel == NULL || tl->toplevel->base == NULL) {
                    continue;
                }
                if (p->w > 0 && p->h > 0 && (p->w != tl->last_w || p->h != tl->last_h)
                    && tl->toplevel->base->initialized) {
                    wlr_xdg_toplevel_set_size(tl->toplevel, p->w, p->h);
                    tl->last_w = p->w;
                    tl->last_h = p->h;
                }

                pixman_region32_t clip;
                pixman_region32_init_rect(&clip, p->x, p->y, (unsigned int)(p->w > 0 ? p->w : 0), (unsigned int)(p->h > 0 ? p->h : 0));
                for (uint32_t j = 0; j < p->occluder_count; j++) {
                    uint32_t idx = p->occluder_start + j;
                    if (idx < out.occluder_count) {
                        xiara_rect_t occ = out.occluders[idx];
                        if (occ.w > 0 && occ.h > 0) {
                            pixman_region32_t occ_reg;
                            pixman_region32_init_rect(&occ_reg, occ.x, occ.y, (unsigned int)occ.w, (unsigned int)occ.h);
                            pixman_region32_subtract(&clip, &clip, &occ_reg);
                            pixman_region32_fini(&occ_reg);
                        }
                    }
                }

                struct render_client_ctx rctx = {
                    .pass = pass,
                    .geom = tl->toplevel->base->geometry,
                    .dst_x = p->x,
                    .dst_y = p->y,
                    .clip = &clip,
                    .now = now,
                };
                wlr_xdg_surface_for_each_surface(tl->toplevel->base, render_surface_iter, &rctx);
                pixman_region32_fini(&clip);
            }

            /* 3. Draw XiaraOS SDF cursor sprite on top of embedded Wayland clients. */
            if (out.client_count > 0 && out.cursor_pixels != NULL && out.cursor_w > 0 && out.cursor_h > 0) {
                struct wlr_texture *ctex = wlr_texture_from_pixels(
                    server->renderer,
                    DRM_FORMAT_ABGR8888,
                    out.cursor_w * 4,
                    out.cursor_w,
                    out.cursor_h,
                    out.cursor_pixels
                );
                if (ctex != NULL) {
                    struct wlr_render_texture_options copts = {
                        .texture = ctex,
                        .dst_box = {
                            .x = out.cursor_x,
                            .y = out.cursor_y,
                            .width = (int)out.cursor_w,
                            .height = (int)out.cursor_h,
                        },
                        .blend_mode = WLR_RENDER_BLEND_MODE_PREMULTIPLIED,
                    };
                    wlr_render_pass_add_texture(pass, &copts);
                    wlr_render_pass_submit(pass);
                    wlr_texture_destroy(ctex);
                } else {
                    wlr_render_pass_submit(pass);
                }
            } else {
                wlr_render_pass_submit(pass);
            }

            pixman_region32_t damage;
            pixman_region32_init(&damage);
            if (server->client_damage || out.client_count > 0 || !server->has_committed_once) {
                pixman_region32_union_rect(&damage, &damage, 0, 0, width, height);
            } else {
                for (uint32_t i = 0; i < out.dirty_count; i++) {
                    xiara_rect_t r = out.dirty_rects[i];
                    if (r.w > 0 && r.h > 0) {
                        pixman_region32_union_rect(&damage, &damage, r.x, r.y, (unsigned int)r.w, (unsigned int)r.h);
                    }
                }
            }
            if (server->has_committed_once && pixman_region32_not_empty(&damage)) {
                wlr_output_state_set_damage(&state, &damage);
            }
            pixman_region32_fini(&damage);

            if (!wlr_output_commit_state(wlr_output, &state)) {
                fprintf(stderr, "[xiara-display] output frame commit failed\n");
            } else {
                server->has_committed_once = true;
            }
            server->client_damage = false;
        }
        wlr_output_state_finish(&state);
    }

    if (out.should_stop) {
        wl_display_terminate(server->wl_display);
        return;
    }

    if (!should_commit) {
        if (output->idle_timer != NULL) {
            wl_event_source_timer_update(output->idle_timer, 16);
        } else {
            wlr_output_schedule_frame(wlr_output);
        }
    } else {
        wlr_output_schedule_frame(wlr_output);
    }
}

static void server_new_output(struct wl_listener *listener, void *data) {
    struct xiara_server *server = wl_container_of(listener, server, new_output);
    struct wlr_output *wlr_output = data;

    if (wlr_output_is_wl(wlr_output)) {
        wlr_wl_output_set_title(wlr_output, "XiaraOS - XiaraUI");
        wlr_wl_output_set_app_id(wlr_output, "xiaraos.ui");
    }

    if (!wlr_output_init_render(wlr_output, server->allocator, server->renderer)) {
        fprintf(stderr, "[xiara-display] failed to init output render\n");
        return;
    }

    struct wlr_output_state state;
    wlr_output_state_init(&state);
    wlr_output_state_set_enabled(&state, true);

    struct wlr_output_mode *mode = wlr_output_preferred_mode(wlr_output);
    if (mode != NULL) {
        wlr_output_state_set_mode(&state, mode);
    } else if (wlr_output->width == 0 || wlr_output->height == 0) {
        wlr_output_state_set_custom_mode(&state, 1280, 720, 0);
    }

    if (!wlr_output_commit_state(wlr_output, &state)) {
        fprintf(stderr, "[xiara-display] initial output commit failed\n");
    }
    wlr_output_state_finish(&state);

    struct xiara_output *output = calloc(1, sizeof(*output));
    output->server = server;
    output->wlr_output = wlr_output;
    output->frame.notify = output_frame;
    wl_signal_add(&wlr_output->events.frame, &output->frame);
    output->request_state.notify = output_request_state;
    wl_signal_add(&wlr_output->events.request_state, &output->request_state);
    output->destroy.notify = output_destroy;
    wl_signal_add(&wlr_output->events.destroy, &output->destroy);
    wl_list_insert(&server->outputs, &output->link);

    wlr_output_layout_add_auto(server->output_layout, wlr_output);

    struct wl_event_loop *loop = wl_display_get_event_loop(server->wl_display);
    output->idle_timer = wl_event_loop_add_timer(loop, output_idle_timer_cb, output);

    wlr_output_schedule_frame(wlr_output);
    printf("[xiara-display] output ready: %s (%dx%d)\n",
        wlr_output->name ? wlr_output->name : "unknown",
        wlr_output->width,
        wlr_output->height);
}

/* --- XDG Shell (Firefox, Qt6/XiaraPaint, GTK, SDL Wayland clients) --- */

static void sync_client_focus(struct xiara_server *server, uint32_t new_focus_id);

static void toplevel_map(struct wl_listener *listener, void *data) {
    struct xiara_toplevel *tl = wl_container_of(listener, tl, map);
    struct xiara_server *server = tl->server;
    tl->mapped = true;

    struct wlr_box geom = tl->toplevel->base->geometry;
    int32_t w = geom.width > 0 ? geom.width : 960;
    int32_t h = geom.height > 0 ? geom.height : 580;
    const char *title = (tl->toplevel->title && tl->toplevel->title[0] != '\0')
        ? tl->toplevel->title
        : (tl->toplevel->app_id ? tl->toplevel->app_id : "Application");

    printf("[xiara-display] xdg toplevel mapped: id=%u title=\"%s\" (%dx%d)\n", tl->client_id, title, w, h);
    fflush(stdout);

    if (server->on_client != NULL) {
        server->on_client(server->user_data, 0, tl->client_id, title, w, h);
    }
    sync_client_focus(server, tl->client_id);
    server->client_damage = true;
    schedule_all_outputs(server);
}

static void toplevel_unmap(struct wl_listener *listener, void *data) {
    struct xiara_toplevel *tl = wl_container_of(listener, tl, unmap);
    struct xiara_server *server = tl->server;
    if (tl->mapped) {
        tl->mapped = false;
        if (server->focused_client_id == tl->client_id) {
            server->focused_client_id = 0;
            wlr_seat_keyboard_notify_clear_focus(server->seat);
        }
        if (server->pointer_focus_surface != NULL
            && wlr_surface_get_root_surface(server->pointer_focus_surface) == tl->toplevel->base->surface) {
            server->pointer_focus_surface = NULL;
            wlr_seat_pointer_notify_clear_focus(server->seat);
        }
        if (server->on_client != NULL) {
            server->on_client(server->user_data, 2, tl->client_id, NULL, 0, 0);
        }
        server->client_damage = true;
        schedule_all_outputs(server);
    }
}

static void toplevel_commit(struct wl_listener *listener, void *data) {
    struct xiara_toplevel *tl = wl_container_of(listener, tl, commit);
    struct xiara_server *server = tl->server;
    if (tl->toplevel->base->initial_commit) {
        if (tl->decoration != NULL) {
            wlr_xdg_toplevel_decoration_v1_set_mode(
                tl->decoration,
                WLR_XDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE
            );
        }
        wlr_xdg_toplevel_set_wm_capabilities(tl->toplevel, 0);
        wlr_xdg_toplevel_set_size(tl->toplevel, 960, 580);
        tl->last_w = 960;
        tl->last_h = 580;
    }
    if (tl->mapped) {
        server->client_damage = true;
    }
    schedule_all_outputs(server);
}

static void toplevel_set_title(struct wl_listener *listener, void *data) {
    struct xiara_toplevel *tl = wl_container_of(listener, tl, set_title);
    struct xiara_server *server = tl->server;
    if (tl->mapped && server->on_client != NULL && tl->toplevel->title != NULL) {
        server->on_client(server->user_data, 1, tl->client_id, tl->toplevel->title, 0, 0);
    }
}

static void toplevel_destroy(struct wl_listener *listener, void *data) {
    struct xiara_toplevel *tl = wl_container_of(listener, tl, destroy);
    struct xiara_server *server = tl->server;
    if (tl->mapped) {
        tl->mapped = false;
        if (server->focused_client_id == tl->client_id) {
            server->focused_client_id = 0;
            wlr_seat_keyboard_notify_clear_focus(server->seat);
        }
        if (server->on_client != NULL) {
            server->on_client(server->user_data, 2, tl->client_id, NULL, 0, 0);
        }
        server->client_damage = true;
        schedule_all_outputs(server);
    }
    if (tl->dec_wrapper != NULL) {
        tl->dec_wrapper->tl = NULL;
        tl->dec_wrapper = NULL;
        tl->decoration = NULL;
    }
    wl_list_remove(&tl->link);
    wl_list_remove(&tl->map.link);
    wl_list_remove(&tl->unmap.link);
    wl_list_remove(&tl->commit.link);
    wl_list_remove(&tl->destroy.link);
    wl_list_remove(&tl->set_title.link);
    free(tl);
}

static void server_new_xdg_toplevel(struct wl_listener *listener, void *data) {
    struct xiara_server *server = wl_container_of(listener, server, new_xdg_toplevel);
    struct wlr_xdg_toplevel *toplevel = data;

    struct xiara_toplevel *tl = calloc(1, sizeof(*tl));
    tl->server = server;
    tl->toplevel = toplevel;
    tl->client_id = ++server->next_client_id;
    tl->mapped = false;

    tl->map.notify = toplevel_map;
    wl_signal_add(&toplevel->base->surface->events.map, &tl->map);
    tl->unmap.notify = toplevel_unmap;
    wl_signal_add(&toplevel->base->surface->events.unmap, &tl->unmap);
    tl->commit.notify = toplevel_commit;
    wl_signal_add(&toplevel->base->surface->events.commit, &tl->commit);
    tl->destroy.notify = toplevel_destroy;
    wl_signal_add(&toplevel->events.destroy, &tl->destroy);
    tl->set_title.notify = toplevel_set_title;
    wl_signal_add(&toplevel->events.set_title, &tl->set_title);

    wl_list_insert(&server->toplevels, &tl->link);
}

static void popup_commit(struct wl_listener *listener, void *data) {
    struct xiara_popup *p = wl_container_of(listener, p, commit);
    if (p->popup->base->initial_commit) {
        wlr_xdg_surface_schedule_configure(p->popup->base);
    }
    p->server->client_damage = true;
    schedule_all_outputs(p->server);
}

static void popup_destroy(struct wl_listener *listener, void *data) {
    struct xiara_popup *p = wl_container_of(listener, p, destroy);
    wl_list_remove(&p->link);
    wl_list_remove(&p->commit.link);
    wl_list_remove(&p->destroy.link);
    free(p);
}

static void server_new_xdg_popup(struct wl_listener *listener, void *data) {
    struct xiara_server *server = wl_container_of(listener, server, new_xdg_popup);
    struct wlr_xdg_popup *popup = data;

    struct xiara_popup *p = calloc(1, sizeof(*p));
    p->server = server;
    p->popup = popup;
    p->commit.notify = popup_commit;
    wl_signal_add(&popup->base->surface->events.commit, &p->commit);
    p->destroy.notify = popup_destroy;
    wl_signal_add(&popup->events.destroy, &p->destroy);
    wl_list_insert(&server->popups, &p->link);
}

static void decoration_request_mode(struct wl_listener *listener, void *data) {
    struct xiara_decoration *d = wl_container_of(listener, d, request_mode);
    if (d->dec != NULL && d->dec->toplevel != NULL && d->dec->toplevel->base->initialized) {
        wlr_xdg_toplevel_decoration_v1_set_mode(
            d->dec,
            WLR_XDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE
        );
    }
}

static void decoration_destroy(struct wl_listener *listener, void *data) {
    struct xiara_decoration *d = wl_container_of(listener, d, destroy);
    if (d->tl != NULL) {
        d->tl->decoration = NULL;
        d->tl->dec_wrapper = NULL;
    }
    wl_list_remove(&d->request_mode.link);
    wl_list_remove(&d->destroy.link);
    free(d);
}

static void server_new_decoration(struct wl_listener *listener, void *data) {
    struct xiara_server *server = wl_container_of(listener, server, new_decoration);
    struct wlr_xdg_toplevel_decoration_v1 *dec = data;

    struct xiara_decoration *d = calloc(1, sizeof(*d));
    d->server = server;
    d->dec = dec;
    d->tl = NULL;

    struct xiara_toplevel *tl;
    wl_list_for_each(tl, &server->toplevels, link) {
        if (tl->toplevel == dec->toplevel) {
            d->tl = tl;
            tl->decoration = dec;
            tl->dec_wrapper = d;
            break;
        }
    }

    d->request_mode.notify = decoration_request_mode;
    wl_signal_add(&dec->events.request_mode, &d->request_mode);
    d->destroy.notify = decoration_destroy;
    wl_signal_add(&dec->events.destroy, &d->destroy);

    if (dec->toplevel != NULL && dec->toplevel->base->initialized) {
        wlr_xdg_toplevel_decoration_v1_set_mode(dec, WLR_XDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE);
    }
}

/* --- Input Forwarding & Seat Sync --- */

static void sync_client_focus(struct xiara_server *server, uint32_t new_focus_id) {
    struct xiara_toplevel *tl = (new_focus_id != 0) ? find_toplevel(server, new_focus_id) : NULL;
    if (new_focus_id == server->focused_client_id) {
        if (new_focus_id == 0) {
            return;
        }
        if (tl != NULL && tl->mapped && tl->toplevel != NULL
            && server->seat->keyboard_state.focused_surface == tl->toplevel->base->surface) {
            return;
        }
    }
    if (server->focused_client_id != 0 && server->focused_client_id != new_focus_id) {
        struct xiara_toplevel *old_tl = find_toplevel(server, server->focused_client_id);
        if (old_tl != NULL && old_tl->toplevel != NULL && old_tl->toplevel->base->initialized) {
            wlr_xdg_toplevel_set_activated(old_tl->toplevel, false);
        }
    }
    server->focused_client_id = new_focus_id;
    if (tl != NULL && tl->mapped && tl->toplevel != NULL) {
        if (tl->toplevel->base->initialized) {
            wlr_xdg_toplevel_set_activated(tl->toplevel, true);
        }
        struct wlr_keyboard *kb = server->active_keyboard;
        if (kb != NULL) {
            wlr_seat_set_keyboard(server->seat, kb);
            wlr_seat_keyboard_notify_enter(
                server->seat,
                tl->toplevel->base->surface,
                kb->keycodes,
                kb->num_keycodes,
                &kb->modifiers
            );
        } else {
            wlr_seat_keyboard_notify_enter(
                server->seat,
                tl->toplevel->base->surface,
                NULL,
                0,
                NULL
            );
        }
        return;
    }
    wlr_seat_keyboard_notify_clear_focus(server->seat);
}

static void dispatch_input_event(struct xiara_server *server, const xiara_input_event_t *ie) {
    xiara_input_result_t res;
    memset(&res, 0, sizeof(res));
    server->on_input(server->user_data, ie, &res);

    if (res.should_stop) {
        wl_display_terminate(server->wl_display);
        return;
    }

    if (res.close_client_id != 0) {
        struct xiara_toplevel *ctl = find_toplevel(server, res.close_client_id);
        if (ctl != NULL && ctl->toplevel != NULL) {
            wlr_xdg_toplevel_send_close(ctl->toplevel);
        }
    }

    if (res.req_res_change != 0) {
        apply_output_resolution(server, res.req_width, res.req_height);
    }

    sync_client_focus(server, res.focused_client_id);

    if (res.forward_client_id != 0) {
        struct xiara_toplevel *tl = find_toplevel(server, res.forward_client_id);
        if (tl != NULL && tl->mapped && tl->toplevel != NULL) {
            if (ie->kind == 3) {
                /* Key event */
                wlr_seat_keyboard_notify_key(
                    server->seat,
                    ie->time_msec,
                    ie->raw_keycode,
                    ie->pressed ? WL_KEYBOARD_KEY_STATE_PRESSED : WL_KEYBOARD_KEY_STATE_RELEASED
                );
            } else {
                struct wlr_box geom = tl->toplevel->base->geometry;
                double sx = 0.0, sy = 0.0;
                struct wlr_surface *surf = wlr_xdg_surface_surface_at(
                    tl->toplevel->base,
                    res.surface_x + geom.x,
                    res.surface_y + geom.y,
                    &sx,
                    &sy
                );
                if (surf == NULL) {
                    surf = tl->toplevel->base->surface;
                    sx = res.surface_x;
                    sy = res.surface_y;
                }
                if (surf != server->pointer_focus_surface) {
                    server->pointer_focus_surface = surf;
                    wlr_seat_pointer_notify_enter(server->seat, surf, sx, sy);
                }
                if (ie->kind == 0 || ie->kind == 1) {
                    wlr_seat_pointer_notify_motion(server->seat, ie->time_msec, sx, sy);
                    wlr_seat_pointer_notify_frame(server->seat);
                } else if (ie->kind == 2) {
                    wlr_seat_pointer_notify_button(
                        server->seat,
                        ie->time_msec,
                        ie->button_or_keysym,
                        ie->pressed ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED
                    );
                    wlr_seat_pointer_notify_frame(server->seat);
                } else if (ie->kind == 4) {
                    wlr_seat_pointer_notify_axis(
                        server->seat,
                        ie->time_msec,
                        (enum wl_pointer_axis)ie->button_or_keysym,
                        ie->dy,
                        (int32_t)ie->dx,
                        WL_POINTER_AXIS_SOURCE_WHEEL,
                        WL_POINTER_AXIS_RELATIVE_DIRECTION_IDENTICAL
                    );
                    wlr_seat_pointer_notify_frame(server->seat);
                }
            }
        }
    } else if (ie->kind == 0 || ie->kind == 1) {
        if (server->pointer_focus_surface != NULL) {
            server->pointer_focus_surface = NULL;
            wlr_seat_pointer_notify_clear_focus(server->seat);
        }
    }

    schedule_all_outputs(server);
}

static void pointer_motion(struct wl_listener *listener, void *data) {
    struct xiara_pointer *ptr = wl_container_of(listener, ptr, motion);
    struct wlr_pointer_motion_event *ev = data;
    xiara_input_event_t ie = {
        .kind = 0,
        .dx = ev->delta_x,
        .dy = ev->delta_y,
        .time_msec = ev->time_msec,
    };
    dispatch_input_event(ptr->server, &ie);
}

static void pointer_motion_abs(struct wl_listener *listener, void *data) {
    struct xiara_pointer *ptr = wl_container_of(listener, ptr, motion_absolute);
    struct wlr_pointer_motion_absolute_event *ev = data;
    xiara_input_event_t ie = {
        .kind = 1,
        .dx = ev->x,
        .dy = ev->y,
        .time_msec = ev->time_msec,
    };
    dispatch_input_event(ptr->server, &ie);
}

static void pointer_button(struct wl_listener *listener, void *data) {
    struct xiara_pointer *ptr = wl_container_of(listener, ptr, button);
    struct wlr_pointer_button_event *ev = data;
    xiara_input_event_t ie = {
        .kind = 2,
        .button_or_keysym = ev->button,
        .pressed = (ev->state == WL_POINTER_BUTTON_STATE_PRESSED) ? 1u : 0u,
        .time_msec = ev->time_msec,
    };
    dispatch_input_event(ptr->server, &ie);
}

static void pointer_axis(struct wl_listener *listener, void *data) {
    struct xiara_pointer *ptr = wl_container_of(listener, ptr, axis);
    struct wlr_pointer_axis_event *ev = data;
    xiara_input_event_t ie = {
        .kind = 4,
        .dx = (double)ev->delta_discrete,
        .dy = ev->delta,
        .button_or_keysym = (uint32_t)ev->orientation,
        .time_msec = ev->time_msec,
    };
    dispatch_input_event(ptr->server, &ie);
}

static void pointer_destroy(struct wl_listener *listener, void *data) {
    struct xiara_pointer *ptr = wl_container_of(listener, ptr, destroy);
    wl_list_remove(&ptr->motion.link);
    wl_list_remove(&ptr->motion_absolute.link);
    wl_list_remove(&ptr->button.link);
    wl_list_remove(&ptr->axis.link);
    wl_list_remove(&ptr->destroy.link);
    free(ptr);
}

static void keyboard_modifiers(struct wl_listener *listener, void *data) {
    struct xiara_keyboard *kb = wl_container_of(listener, kb, modifiers);
    if (kb->server->focused_client_id != 0) {
        wlr_seat_set_keyboard(kb->server->seat, kb->wlr_keyboard);
        wlr_seat_keyboard_notify_modifiers(kb->server->seat, &kb->wlr_keyboard->modifiers);
    }
}

static void keyboard_key(struct wl_listener *listener, void *data) {
    struct xiara_keyboard *kb = wl_container_of(listener, kb, key);
    struct wlr_keyboard_key_event *ev = data;
    kb->server->active_keyboard = kb->wlr_keyboard;

    uint32_t keycode = ev->keycode + 8;
    const xkb_keysym_t *syms = NULL;
    int nsyms = 0;
    if (kb->wlr_keyboard->xkb_state != NULL) {
        nsyms = xkb_state_key_get_syms(kb->wlr_keyboard->xkb_state, keycode, &syms);
    }
    uint32_t mods = wlr_keyboard_get_modifiers(kb->wlr_keyboard);
    if (nsyms == 0) {
        xiara_input_event_t ie = {
            .kind = 3,
            .button_or_keysym = 0,
            .pressed = (ev->state == WL_KEYBOARD_KEY_STATE_PRESSED) ? 1u : 0u,
            .modifiers = mods,
            .raw_keycode = ev->keycode,
            .time_msec = ev->time_msec,
        };
        dispatch_input_event(kb->server, &ie);
        return;
    }
    for (int i = 0; i < nsyms; i++) {
        xiara_input_event_t ie = {
            .kind = 3,
            .button_or_keysym = (uint32_t)syms[i],
            .pressed = (ev->state == WL_KEYBOARD_KEY_STATE_PRESSED) ? 1u : 0u,
            .modifiers = mods,
            .raw_keycode = ev->keycode,
            .time_msec = ev->time_msec,
        };
        dispatch_input_event(kb->server, &ie);
    }
}

static void keyboard_destroy(struct wl_listener *listener, void *data) {
    struct xiara_keyboard *kb = wl_container_of(listener, kb, destroy);
    if (kb->server->active_keyboard == kb->wlr_keyboard) {
        kb->server->active_keyboard = NULL;
    }
    wl_list_remove(&kb->key.link);
    wl_list_remove(&kb->modifiers.link);
    wl_list_remove(&kb->destroy.link);
    free(kb);
}

static void server_new_input(struct wl_listener *listener, void *data) {
    struct xiara_server *server = wl_container_of(listener, server, new_input);
    struct wlr_input_device *device = data;

    if (device->type == WLR_INPUT_DEVICE_POINTER) {
        struct wlr_pointer *wlr_ptr = wlr_pointer_from_input_device(device);
        struct xiara_pointer *ptr = calloc(1, sizeof(*ptr));
        ptr->server = server;
        ptr->wlr_pointer = wlr_ptr;
        ptr->motion.notify = pointer_motion;
        wl_signal_add(&wlr_ptr->events.motion, &ptr->motion);
        ptr->motion_absolute.notify = pointer_motion_abs;
        wl_signal_add(&wlr_ptr->events.motion_absolute, &ptr->motion_absolute);
        ptr->button.notify = pointer_button;
        wl_signal_add(&wlr_ptr->events.button, &ptr->button);
        ptr->axis.notify = pointer_axis;
        wl_signal_add(&wlr_ptr->events.axis, &ptr->axis);
        ptr->destroy.notify = pointer_destroy;
        wl_signal_add(&device->events.destroy, &ptr->destroy);
    } else if (device->type == WLR_INPUT_DEVICE_KEYBOARD) {
        struct wlr_keyboard *wlr_kb = wlr_keyboard_from_input_device(device);
        struct xkb_context *ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
        if (ctx != NULL) {
            struct xkb_keymap *keymap = xkb_keymap_new_from_names(ctx, NULL, XKB_KEYMAP_COMPILE_NO_FLAGS);
            if (keymap != NULL) {
                wlr_keyboard_set_keymap(wlr_kb, keymap);
                xkb_keymap_unref(keymap);
            }
            xkb_context_unref(ctx);
        }
        server->active_keyboard = wlr_kb;
        wlr_seat_set_keyboard(server->seat, wlr_kb);

        struct xiara_keyboard *kb = calloc(1, sizeof(*kb));
        kb->server = server;
        kb->wlr_keyboard = wlr_kb;
        kb->key.notify = keyboard_key;
        wl_signal_add(&wlr_kb->events.key, &kb->key);
        kb->modifiers.notify = keyboard_modifiers;
        wl_signal_add(&wlr_kb->events.modifiers, &kb->modifiers);
        kb->destroy.notify = keyboard_destroy;
        wl_signal_add(&device->events.destroy, &kb->destroy);
    }
}

/* --- Direct Linux evdev Input (for minimal QEMU/bare-metal initramfs without udevd) --- */

struct xiara_evdev_dev {
    struct wl_list link;
    struct xiara_server *server;
    struct wl_event_source *source;
    int fd;
    bool has_abs;
    int32_t abs_x_min;
    int32_t abs_x_max;
    int32_t abs_y_min;
    int32_t abs_y_max;
    double norm_x;
    double norm_y;
    bool abs_dirty;
};

static int evdev_readable_cb(int fd, uint32_t mask, void *data) {
    struct xiara_evdev_dev *dev = data;
    struct xiara_server *server = dev->server;
    struct input_event events[32];
    ssize_t n;

    while ((n = read(fd, events, sizeof(events))) > 0) {
        int count = (int)(n / (ssize_t)sizeof(struct input_event));
        for (int i = 0; i < count; i++) {
            struct input_event *ev = &events[i];
            if (ev->type == EV_ABS && dev->has_abs) {
                if (ev->code == ABS_X) {
                    int32_t range = dev->abs_x_max - dev->abs_x_min;
                    if (range > 0) {
                        dev->norm_x = (double)(ev->value - dev->abs_x_min) / (double)range;
                        dev->abs_dirty = true;
                    }
                } else if (ev->code == ABS_Y) {
                    int32_t range = dev->abs_y_max - dev->abs_y_min;
                    if (range > 0) {
                        dev->norm_y = (double)(ev->value - dev->abs_y_min) / (double)range;
                        dev->abs_dirty = true;
                    }
                }
            } else if (ev->type == EV_SYN && ev->code == SYN_REPORT) {
                if (dev->abs_dirty) {
                    dev->abs_dirty = false;
                    xiara_input_event_t ie = {
                        .kind = 1,
                        .dx = dev->norm_x,
                        .dy = dev->norm_y,
                        .time_msec = now_msec(),
                    };
                    dispatch_input_event(server, &ie);
                }
            } else if (ev->type == EV_REL) {
                if (ev->code == REL_X || ev->code == REL_Y) {
                    xiara_input_event_t ie = {
                        .kind = 0,
                        .dx = (ev->code == REL_X) ? (double)ev->value : 0.0,
                        .dy = (ev->code == REL_Y) ? (double)ev->value : 0.0,
                        .time_msec = now_msec(),
                    };
                    dispatch_input_event(server, &ie);
                } else if (ev->code == REL_WHEEL) {
                    xiara_input_event_t ie = {
                        .kind = 4,
                        .dx = (double)(-ev->value * 120),
                        .dy = (double)(-ev->value * 15.0),
                        .button_or_keysym = WL_POINTER_AXIS_VERTICAL_SCROLL,
                        .time_msec = now_msec(),
                    };
                    dispatch_input_event(server, &ie);
                }
            } else if (ev->type == EV_KEY) {
                if (ev->code >= BTN_MOUSE && ev->code <= BTN_TASK) {
                    xiara_input_event_t ie = {
                        .kind = 2,
                        .button_or_keysym = ev->code,
                        .pressed = (ev->value != 0) ? 1u : 0u,
                        .time_msec = now_msec(),
                    };
                    dispatch_input_event(server, &ie);
                } else if (ev->code < 256 && ev->value != 2 && server->evdev_xkb_state != NULL) {
                    uint32_t keycode = (uint32_t)ev->code + 8u;
                    xkb_state_update_key(
                        server->evdev_xkb_state,
                        keycode,
                        (ev->value != 0) ? XKB_KEY_DOWN : XKB_KEY_UP
                    );
                    if (server->evdev_wlr_kb_init) {
                        server->evdev_wlr_kb.modifiers.depressed =
                            xkb_state_serialize_mods(server->evdev_xkb_state, XKB_STATE_MODS_DEPRESSED);
                        server->evdev_wlr_kb.modifiers.latched =
                            xkb_state_serialize_mods(server->evdev_xkb_state, XKB_STATE_MODS_LATCHED);
                        server->evdev_wlr_kb.modifiers.locked =
                            xkb_state_serialize_mods(server->evdev_xkb_state, XKB_STATE_MODS_LOCKED);
                        server->evdev_wlr_kb.modifiers.group =
                            xkb_state_serialize_layout(server->evdev_xkb_state, XKB_STATE_LAYOUT_EFFECTIVE);
                    }
                    const xkb_keysym_t *syms = NULL;
                    int nsyms = xkb_state_key_get_syms(server->evdev_xkb_state, keycode, &syms);
                    uint32_t mods = 0;
                    if (xkb_state_mod_name_is_active(server->evdev_xkb_state, XKB_MOD_NAME_CTRL, XKB_STATE_MODS_EFFECTIVE) > 0) {
                        mods |= (1u << 2);
                    }
                    if (xkb_state_mod_name_is_active(server->evdev_xkb_state, XKB_MOD_NAME_ALT, XKB_STATE_MODS_EFFECTIVE) > 0) {
                        mods |= (1u << 3);
                    }
                    if (nsyms == 0) {
                        xiara_input_event_t ie = {
                            .kind = 3,
                            .button_or_keysym = 0,
                            .pressed = (ev->value != 0) ? 1u : 0u,
                            .modifiers = mods,
                            .raw_keycode = ev->code,
                            .time_msec = now_msec(),
                        };
                        dispatch_input_event(server, &ie);
                    } else {
                        for (int s = 0; s < nsyms; s++) {
                            xiara_input_event_t ie = {
                                .kind = 3,
                                .button_or_keysym = (uint32_t)syms[s],
                                .pressed = (ev->value != 0) ? 1u : 0u,
                                .modifiers = mods,
                                .raw_keycode = ev->code,
                                .time_msec = now_msec(),
                            };
                            dispatch_input_event(server, &ie);
                        }
                    }
                    if (server->evdev_wlr_kb_init && server->focused_client_id != 0) {
                        wlr_seat_set_keyboard(server->seat, &server->evdev_wlr_kb);
                        wlr_seat_keyboard_notify_modifiers(
                            server->seat,
                            &server->evdev_wlr_kb.modifiers
                        );
                    }
                }
            }
        }
    }
    return 0;
}

static const struct wlr_keyboard_impl xiara_evdev_kb_impl = {
    .name = "xiara-evdev-kb",
};

static void evdev_setup(struct xiara_server *server, struct wl_event_loop *loop) {
    server->evdev_xkb_ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
    if (server->evdev_xkb_ctx != NULL) {
        server->evdev_xkb_keymap = xkb_keymap_new_from_names(
            server->evdev_xkb_ctx,
            NULL,
            XKB_KEYMAP_COMPILE_NO_FLAGS
        );
        if (server->evdev_xkb_keymap != NULL) {
            server->evdev_xkb_state = xkb_state_new(server->evdev_xkb_keymap);
        }
    }

    wlr_keyboard_init(&server->evdev_wlr_kb, &xiara_evdev_kb_impl, "xiara-evdev-kb");
    server->evdev_wlr_kb_init = true;
    if (server->evdev_xkb_keymap != NULL) {
        wlr_keyboard_set_keymap(&server->evdev_wlr_kb, server->evdev_xkb_keymap);
    }
    wlr_keyboard_set_repeat_info(&server->evdev_wlr_kb, 25, 400);
    server->active_keyboard = &server->evdev_wlr_kb;
    wlr_seat_set_keyboard(server->seat, &server->evdev_wlr_kb);
    printf("[xiara-display] evdev virtual keyboard attached to seat0\n");

    DIR *dir = opendir("/dev/input");
    if (dir == NULL) {
        fprintf(stderr, "[xiara-display] /dev/input not available: %s\n", strerror(errno));
        return;
    }

    struct dirent *ent;
    while ((ent = readdir(dir)) != NULL) {
        if (strncmp(ent->d_name, "event", 5) != 0) {
            continue;
        }
        char path[280];
        snprintf(path, sizeof(path), "/dev/input/%s", ent->d_name);
        int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
        if (fd < 0) {
            continue;
        }

        unsigned long ev_bits = 0;
        if (ioctl(fd, EVIOCGBIT(0, sizeof(ev_bits)), &ev_bits) < 0) {
            close(fd);
            continue;
        }

        bool has_key = (ev_bits & (1UL << EV_KEY)) != 0;
        bool has_rel = (ev_bits & (1UL << EV_REL)) != 0;
        bool has_abs = (ev_bits & (1UL << EV_ABS)) != 0;
        if (!has_key && !has_rel && !has_abs) {
            close(fd);
            continue;
        }

        struct xiara_evdev_dev *dev = calloc(1, sizeof(*dev));
        dev->server = server;
        dev->fd = fd;
        dev->has_abs = has_abs;
        dev->abs_x_min = 0;
        dev->abs_x_max = 32767;
        dev->abs_y_min = 0;
        dev->abs_y_max = 32767;
        dev->norm_x = 0.5;
        dev->norm_y = 0.5;

        if (has_abs) {
            struct input_absinfo abs_x, abs_y;
            if (ioctl(fd, EVIOCGABS(ABS_X), &abs_x) == 0 && abs_x.maximum > abs_x.minimum) {
                dev->abs_x_min = abs_x.minimum;
                dev->abs_x_max = abs_x.maximum;
            }
            if (ioctl(fd, EVIOCGABS(ABS_Y), &abs_y) == 0 && abs_y.maximum > abs_y.minimum) {
                dev->abs_y_min = abs_y.minimum;
                dev->abs_y_max = abs_y.maximum;
            }
        }

        char name[128] = "unknown";
        ioctl(fd, EVIOCGNAME(sizeof(name)), name);

        dev->source = wl_event_loop_add_fd(loop, fd, WL_EVENT_READABLE, evdev_readable_cb, dev);
        if (dev->source == NULL) {
            close(fd);
            free(dev);
            continue;
        }
        wl_list_insert(&server->evdev_devs, &dev->link);
        printf("[xiara-display] evdev attached: %s (%s)%s%s%s\n",
            path,
            name,
            has_abs ? " [abs]" : "",
            has_rel ? " [rel]" : "",
            has_key ? " [key]" : "");
    }
    closedir(dir);
}

static void evdev_cleanup(struct xiara_server *server) {
    struct xiara_evdev_dev *dev, *tmp;
    wl_list_for_each_safe(dev, tmp, &server->evdev_devs, link) {
        if (dev->source != NULL) {
            wl_event_source_remove(dev->source);
        }
        close(dev->fd);
        wl_list_remove(&dev->link);
        free(dev);
    }
    if (server->evdev_wlr_kb_init) {
        if (server->active_keyboard == &server->evdev_wlr_kb) {
            server->active_keyboard = NULL;
        }
        wlr_keyboard_finish(&server->evdev_wlr_kb);
        server->evdev_wlr_kb_init = false;
    }
    if (server->evdev_xkb_state != NULL) {
        xkb_state_unref(server->evdev_xkb_state);
        server->evdev_xkb_state = NULL;
    }
    if (server->evdev_xkb_keymap != NULL) {
        xkb_keymap_unref(server->evdev_xkb_keymap);
        server->evdev_xkb_keymap = NULL;
    }
    if (server->evdev_xkb_ctx != NULL) {
        xkb_context_unref(server->evdev_xkb_ctx);
        server->evdev_xkb_ctx = NULL;
    }
}

int32_t xiara_display_run(
    void *user_data,
    xiara_frame_cb_t on_frame,
    xiara_input_cb_t on_input,
    xiara_client_cb_t on_client
) {
    wlr_log_init(WLR_INFO, NULL);

    struct xiara_server server;
    memset(&server, 0, sizeof(server));
    server.user_data = user_data;
    server.on_frame = on_frame;
    server.on_input = on_input;
    server.on_client = on_client;
    server.auto_resolution = true;
    server.uevent_fd = -1;
    wl_list_init(&server.outputs);
    wl_list_init(&server.evdev_devs);
    wl_list_init(&server.toplevels);
    wl_list_init(&server.popups);

    server.wl_display = wl_display_create();
    if (server.wl_display == NULL) {
        fprintf(stderr, "[xiara-display] wl_display_create failed\n");
        return -1;
    }

    struct wl_event_loop *loop = wl_display_get_event_loop(server.wl_display);
    server.backend = wlr_backend_autocreate(loop, NULL);
    if (server.backend == NULL) {
        fprintf(stderr, "[xiara-display] wlr_backend_autocreate failed\n");
        wl_display_destroy(server.wl_display);
        return -2;
    }

    server.renderer = wlr_renderer_autocreate(server.backend);
    if (server.renderer == NULL) {
        fprintf(stderr, "[xiara-display] wlr_renderer_autocreate failed\n");
        wl_display_destroy(server.wl_display);
        return -3;
    }

    wlr_renderer_init_wl_display(server.renderer, server.wl_display);

    server.allocator = wlr_allocator_autocreate(server.backend, server.renderer);
    if (server.allocator == NULL) {
        fprintf(stderr, "[xiara-display] wlr_allocator_autocreate failed\n");
        wlr_renderer_destroy(server.renderer);
        wl_display_destroy(server.wl_display);
        return -4;
    }

    server.output_layout = wlr_output_layout_create(server.wl_display);
    server.compositor = wlr_compositor_create(server.wl_display, 6, server.renderer);
    server.subcompositor = wlr_subcompositor_create(server.wl_display);
    wlr_data_device_manager_create(server.wl_display);

    server.xdg_shell = wlr_xdg_shell_create(server.wl_display, 5);
    server.new_xdg_toplevel.notify = server_new_xdg_toplevel;
    wl_signal_add(&server.xdg_shell->events.new_toplevel, &server.new_xdg_toplevel);
    server.new_xdg_popup.notify = server_new_xdg_popup;
    wl_signal_add(&server.xdg_shell->events.new_popup, &server.new_xdg_popup);

    server.xdg_decoration = wlr_xdg_decoration_manager_v1_create(server.wl_display);
    server.new_decoration.notify = server_new_decoration;
    wl_signal_add(&server.xdg_decoration->events.new_toplevel_decoration, &server.new_decoration);

    server.seat = wlr_seat_create(server.wl_display, "seat0");
    wlr_seat_set_capabilities(server.seat, WL_SEAT_CAPABILITY_POINTER | WL_SEAT_CAPABILITY_KEYBOARD);

    const char *wl_socket = wl_display_add_socket_auto(server.wl_display);
    if (wl_socket != NULL) {
        printf("[xiara-display] Wayland compositor socket: %s\n", wl_socket);
        fflush(stdout);
        if (server.on_client != NULL) {
            server.on_client(server.user_data, 3, 0, wl_socket, 0, 0);
        }
    } else {
        fprintf(stderr, "[xiara-display] warning: wl_display_add_socket_auto failed\n");
    }

    server.new_output.notify = server_new_output;
    wl_signal_add(&server.backend->events.new_output, &server.new_output);

    server.new_input.notify = server_new_input;
    wl_signal_add(&server.backend->events.new_input, &server.new_input);

    if (!wlr_backend_start(server.backend)) {
        fprintf(stderr, "[xiara-display] wlr_backend_start failed\n");
        wl_list_remove(&server.new_output.link);
        wl_list_remove(&server.new_input.link);
        wl_list_remove(&server.new_xdg_toplevel.link);
        wl_list_remove(&server.new_xdg_popup.link);
        wl_list_remove(&server.new_decoration.link);
        wlr_allocator_destroy(server.allocator);
        wlr_renderer_destroy(server.renderer);
        wl_display_destroy(server.wl_display);
        return -5;
    }

    const char *evdev_env = getenv("XIARA_EVDEV_INPUT");
    bool use_evdev = (evdev_env != NULL && strcmp(evdev_env, "1") == 0)
        || (getenv("WAYLAND_DISPLAY") == NULL && (evdev_env == NULL || strcmp(evdev_env, "0") != 0));
    if (use_evdev) {
        evdev_setup(&server, loop);
    }

    int ufd = socket(PF_NETLINK, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, NETLINK_KOBJECT_UEVENT);
    if (ufd >= 0) {
        struct sockaddr_nl addr;
        memset(&addr, 0, sizeof(addr));
        addr.nl_family = AF_NETLINK;
        addr.nl_groups = 1;
        if (bind(ufd, (struct sockaddr *)&addr, sizeof(addr)) == 0) {
            server.uevent_fd = ufd;
            server.uevent_source = wl_event_loop_add_fd(
                loop, ufd, WL_EVENT_READABLE, uevent_readable_cb, &server);
            printf("[xiara-display] DRM hotplug uevent listener active\n");
            fflush(stdout);
        } else {
            fprintf(stderr, "[xiara-display] warning: netlink uevent bind failed: %s\n", strerror(errno));
            close(ufd);
        }
    }

    server.auto_res_timer = wl_event_loop_add_timer(loop, auto_res_timer_cb, &server);
    if (server.auto_res_timer != NULL) {
        wl_event_source_timer_update(server.auto_res_timer, 350);
        printf("[xiara-display] auto-resolution monitor active\n");
        fflush(stdout);
    }

    wl_display_run(server.wl_display);

    if (server.auto_res_timer != NULL) {
        wl_event_source_remove(server.auto_res_timer);
        server.auto_res_timer = NULL;
    }
    if (server.uevent_source != NULL) {
        wl_event_source_remove(server.uevent_source);
        server.uevent_source = NULL;
    }
    if (server.uevent_fd >= 0) {
        close(server.uevent_fd);
        server.uevent_fd = -1;
    }
    evdev_cleanup(&server);
    if (server.ui_tex != NULL) {
        wlr_texture_destroy(server.ui_tex);
        server.ui_tex = NULL;
    }
    wl_list_remove(&server.new_output.link);
    wl_list_remove(&server.new_input.link);
    wl_list_remove(&server.new_xdg_toplevel.link);
    wl_list_remove(&server.new_xdg_popup.link);
    wl_list_remove(&server.new_decoration.link);
    wl_display_destroy_clients(server.wl_display);
    wlr_allocator_destroy(server.allocator);
    wlr_renderer_destroy(server.renderer);
    wl_display_destroy(server.wl_display);
    return 0;
}
