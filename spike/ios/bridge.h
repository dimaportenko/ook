// PROTOTYPE (ook #7): C ABI of book-ios.
#include <stdbool.h>
#include <stdint.h>
typedef struct Host Host;
typedef struct { bool drew; bool animating; double wake_after; uint64_t cpu_us; } OokFrame;
typedef struct { double fonts_ms; double layout_ms; uint32_t pages; double raster_max_ms; double raster_mean_ms; } OokStats;
Host *ook_create(void *layer, float width, float height, float scale, float safe_top, float safe_bottom,
                 void *wake_ctx, void (*wake_fn)(void *));
OokFrame ook_frame(Host *h);
void ook_resize(Host *h, float width, float height, float scale);
void ook_touch(Host *h, uint64_t id, int32_t phase, float x, float y, double time);
void ook_pointer(Host *h, int32_t phase, float x, float y);
uint32_t ook_page(Host *h);
const char *ook_selected(Host *h);
OokStats ook_stats(Host *h);
void ook_detach(Host *h);
void *ook_a11y_create_view(float width, float height);
