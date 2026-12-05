#ifndef RELAY_MOBILE_H
#define RELAY_MOBILE_H
#include <stddef.h>
#include <stdint.h>
// ABI v1. UTF-8 JSON request (not NUL-terminated); blocking, thread-safe.
// Only the app's native code may call this API. Never expose it to web content.
char *relay_mobile_call(const uint8_t *bytes, size_t length);
// Free each returned pointer exactly once, after copying its UTF-8 JSON.
void relay_mobile_free(char *value);
#endif
