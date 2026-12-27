#define _GNU_SOURCE
#include <dlfcn.h>
#include <stddef.h>

typedef void (*set_decorated_fn)(void *window, int setting);
typedef void (*widget_fn)(void *widget);
typedef size_t (*get_type_fn)(void);
typedef int (*is_a_fn)(void *instance, size_t iface_type);

static set_decorated_fn real_set_decorated(void) {
    static set_decorated_fn fn = NULL;
    if (!fn) {
        fn = (set_decorated_fn)dlsym(RTLD_NEXT, "gtk_window_set_decorated");
    }
    return fn;
}

static int is_gtk_window(void *widget) {
    static get_type_fn win_type_fn = NULL;
    static is_a_fn check_is_a = NULL;
    if (!widget) {
        return 0;
    }
    if (!win_type_fn) {
        win_type_fn = (get_type_fn)dlsym(RTLD_NEXT, "gtk_window_get_type");
    }
    if (!check_is_a) {
        check_is_a = (is_a_fn)dlsym(RTLD_NEXT, "g_type_check_instance_is_a");
    }
    if (!win_type_fn || !check_is_a) {
        return 0;
    }
    return check_is_a(widget, win_type_fn());
}

void gtk_window_set_decorated(void *window, int setting) {
    (void)setting;
    set_decorated_fn fn = real_set_decorated();
    if (fn) {
        fn(window, 0);
    }
}

void gtk_widget_realize(void *widget) {
    static widget_fn real_fn = NULL;
    if (!real_fn) {
        real_fn = (widget_fn)dlsym(RTLD_NEXT, "gtk_widget_realize");
    }
    if (is_gtk_window(widget)) {
        set_decorated_fn sd = real_set_decorated();
        if (sd) {
            sd(widget, 0);
        }
    }
    if (real_fn) {
        real_fn(widget);
    }
}

void gtk_widget_show(void *widget) {
    static widget_fn real_fn = NULL;
    if (!real_fn) {
        real_fn = (widget_fn)dlsym(RTLD_NEXT, "gtk_widget_show");
    }
    if (is_gtk_window(widget)) {
        set_decorated_fn sd = real_set_decorated();
        if (sd) {
            sd(widget, 0);
        }
    }
    if (real_fn) {
        real_fn(widget);
    }
}
