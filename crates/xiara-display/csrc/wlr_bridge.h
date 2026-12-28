#ifndef XIARA_WLR_BRIDGE_H
#define XIARA_WLR_BRIDGE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    int32_t x;
    int32_t y;
    int32_t w;
    int32_t h;
} xiara_rect_t;

typedef struct {
    uint32_t client_id;
    int32_t x;
    int32_t y;
    int32_t w;
    int32_t h;
    int32_t focused;
    uint32_t occluder_start;
    uint32_t occluder_count;
} xiara_client_placement_t;

typedef struct {
    const uint8_t *pixels;
    uint32_t width;
    uint32_t height;
    const xiara_rect_t *dirty_rects;
    uint32_t dirty_count;
    int32_t should_stop;
    const xiara_client_placement_t *clients;
    uint32_t client_count;
    const xiara_rect_t *occluders;
    uint32_t occluder_count;
    const uint8_t *cursor_pixels;
    int32_t cursor_x;
    int32_t cursor_y;
    uint32_t cursor_w;
    uint32_t cursor_h;
} xiara_frame_out_t;

typedef struct {
    uint32_t kind; /* 0=motion, 1=motion_abs, 2=button, 3=key, 4=axis */
    double dx;
    double dy;
    uint32_t button_or_keysym;
    uint32_t pressed;
    uint32_t modifiers;
    uint32_t raw_keycode;
    uint32_t time_msec;
} xiara_input_event_t;

typedef struct {
    int32_t should_stop;
    uint32_t forward_client_id;
    double surface_x;
    double surface_y;
    uint32_t focused_client_id;
    uint32_t close_client_id;
    int32_t req_width;
    int32_t req_height;
    int32_t req_res_change;
} xiara_input_result_t;

typedef void (*xiara_frame_cb_t)(
    void *user_data,
    uint32_t width,
    uint32_t height,
    xiara_frame_out_t *out
);

typedef void (*xiara_input_cb_t)(
    void *user_data,
    const xiara_input_event_t *event,
    xiara_input_result_t *res
);

/* kind: 0=mapped, 1=title_changed, 2=unmapped/destroyed, 3=socket_ready */
typedef void (*xiara_client_cb_t)(
    void *user_data,
    uint32_t kind,
    uint32_t client_id,
    const char *title,
    int32_t w,
    int32_t h
);

int32_t xiara_display_run(
    void *user_data,
    xiara_frame_cb_t on_frame,
    xiara_input_cb_t on_input,
    xiara_client_cb_t on_client
);

#ifdef __cplusplus
}
#endif

#endif
