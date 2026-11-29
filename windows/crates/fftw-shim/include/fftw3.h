/* The subset of FFTW 3's API that swh-plugins' util/pitchscale.c uses,
 * implemented in Rust by the fftw-shim crate (realfft). Same semantics:
 * unnormalised r2r transforms in FFTW's halfcomplex layout, plans bound
 * to the arrays they were created with. */
#ifndef FFTW3_SHIM_H
#define FFTW3_SHIM_H

typedef struct fftwf_plan_s *fftwf_plan;
typedef int fftwf_r2r_kind;

#define FFTW_R2HC 0
#define FFTW_HC2R 1
#define FFTW_MEASURE (0U)
#define FFTW_ESTIMATE (1U << 6)

fftwf_plan fftwf_plan_r2r_1d(int n, float *in, float *out, fftwf_r2r_kind kind, unsigned flags);
void fftwf_execute(const fftwf_plan plan);
void fftwf_destroy_plan(fftwf_plan plan);

#endif
