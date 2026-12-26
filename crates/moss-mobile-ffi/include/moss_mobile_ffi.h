#ifndef MOSS_MOBILE_FFI_H
#define MOSS_MOBILE_FFI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MossHandle MossHandle;

/// Opens (or creates) a local Moss mobile store inside `data_dir`.
/// Returns NULL on error and populates `*out_error` (free with `moss_string_free`).
MossHandle *moss_open(const char *data_dir, char **out_error);

/// Closes and frees a `MossHandle`.
void moss_close(MossHandle *handle);

/// Executes a JSON request against the store and returns a freshly allocated UTF-8 JSON response.
/// The caller must free the returned string with `moss_string_free`.
char *moss_invoke(MossHandle *handle, const char *request_json);

/// Frees a UTF-8 string returned by `moss_open` or `moss_invoke`.
void moss_string_free(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* MOSS_MOBILE_FFI_H */
