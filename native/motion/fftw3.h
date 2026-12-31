// In place of FFTW: MVTools only wants it to compare blocks by their
// frequencies (its "dct" option), which Viddy never asks for.
#pragma once
#include <cstddef>
#include <cstdio>
#include <cstdlib>
typedef void* fftwf_plan;
typedef int fftwf_r2r_kind;
enum { FFTW_REDFT10 = 5, FFTW_REDFT01 = 4, FFTW_ESTIMATE = 64 };
inline void* fftwf_malloc(size_t n) { return malloc(n); }
inline void fftwf_free(void* p) { free(p); }
inline fftwf_plan fftwf_plan_r2r_2d(int, int, float*, float*, fftwf_r2r_kind, fftwf_r2r_kind,
                                    unsigned) {
    abort();
}
inline void fftwf_destroy_plan(fftwf_plan) {}
inline void fftwf_execute_r2r(fftwf_plan, float*, float*) { abort(); }
