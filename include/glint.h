/*
 * Glint C ABI — shared effect geometry for KitWM and native Bwliss.
 *
 * All types and function signatures here are stable within ABI revision 1.
 * Check glint_abi_version() before calling any other function. The library
 * never takes ownership of caller memory and does not retain pointers.
 */
#ifndef GLINT_H
#define GLINT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Must match glint_abi_version(). */
#define GLINT_ABI_VERSION 1u

/* Return codes for the functions below. Existing values are frozen. */
#define GLINT_OK           0
#define GLINT_NULL        -1  /* A required pointer argument was NULL. */
#define GLINT_SHORT_BUFFER -2 /* Output buffer was smaller than the mask. */
#define GLINT_BAD_SIZE    -3  /* Dimensions or radii were rejected. */

/*
 * Per-corner radii in logical pixels. Field order is fixed:
 * top-left, top-right, bottom-right, bottom-left.
 */
typedef struct GlintRadii {
    float top_left;
    float top_right;
    float bottom_right;
    float bottom_left;
} GlintRadii;

/*
 * Returns the encoded library version (major << 16 | minor << 8 | patch).
 * This is not the ABI revision; use glint_abi_version() for ABI checks.
 */
uint32_t glint_version(void);

/* Returns a static NUL-terminated version string ("0.1.0"). */
const char *glint_version_string(void);

/*
 * Returns the implementation's C ABI revision. This slice returns 1.
 * New symbols may be added without changing this value; callers must reject
 * a library whose revision does not equal the revision they were built for.
 */
uint32_t glint_abi_version(void);

/*
 * Fits per-corner radii to a width by height rectangle.
 *
 * Uses the same algorithm as CornerRadius::fitted:
 *  - negative finite radii are clamped to zero;
 *  - adjacent corners are scaled down when their sum exceeds a side;
 *  - each corner is capped at min(width, height) / 2.
 *
 * Parameters:
 *   width, height  rectangle size in logical pixels; must be finite and > 0.
 *   radii          input radii; all four fields must be finite (negative finite
 *                  values are accepted and clamped to zero).
 *   out            non-NULL pointer to caller-owned writable storage.
 *
 * Returns GLINT_OK and writes the fitted radii to *out. Returns GLINT_NULL
 * without touching *out when out is NULL. Returns GLINT_BAD_SIZE without
 * touching *out when width/height are non-positive or non-finite, or any input
 * radius is non-finite (NaN or infinity). out must be correctly aligned and
 * valid for a write of GlintRadii.
 */
int32_t glint_fit_radii(float width,
                          float height,
                          GlintRadii radii,
                          GlintRadii *out);

/*
 * Fills out (width * height bytes) with an anti-aliased rounded-rectangle
 * coverage mask. Returns GLINT_NULL if out is NULL, GLINT_BAD_SIZE for
 * unsupported dimensions/radii, GLINT_SHORT_BUFFER if out_len is too small,
 * and GLINT_OK on success. out must be valid for out_len bytes of writes.
 */
int32_t glint_rounded_mask(uint32_t width,
                             uint32_t height,
                             GlintRadii radii,
                             float scale,
                             uint8_t *out,
                             size_t out_len);

/*
 * Returns one rounded-rectangle coverage sample in 0..=255, or -1 when the
 * dimensions are zero or x/y are out of bounds.
 */
int32_t glint_rounded_sample(uint32_t width,
                               uint32_t height,
                               GlintRadii radii,
                               float scale,
                               uint32_t x,
                               uint32_t y);

#ifdef __cplusplus
}
#endif

#endif /* GLINT_H */
