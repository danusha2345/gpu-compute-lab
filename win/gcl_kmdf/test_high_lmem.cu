// SPDX-License-Identifier: GPL-2.0-only
// Standalone CUDA validation test for High-LMEM pools:
//   1. 508 KiB/thread (520,000 B -> ~61 GiB unthrottled on 41 TPCs; passes on Native 621.47 & GCL6 v3.4.0)
//   2. ~16 MiB/thread (16,776,000 B, matching gpucc k_pp_build_template 0x00fffda0 -> 1.92 TiB unthrottled;
//      passes on GCL6 v3.4.0 Throttled + 3-Level-Aliased High-LMEM Pool; Native NVIDIA caps stack at 512 KiB)
// Followed immediately by a full-GPU unthrottled <<<82, 256>>> kernel to verify MAX_SM_COUNT restore.

#include <cuda_runtime.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define LMEM_508K_WORDS 130000u  /* 520,000 bytes (508 KiB) */
#define LMEM_16M_WORDS  4194000u /* 16,776,000 bytes (~16 MiB, <= 0x00fffda0) */
#define NORMAL_BLOCKS   82u
#define NORMAL_THREADS  256u
#define NORMAL_TOTAL    (NORMAL_BLOCKS * NORMAL_THREADS)
#define MAX_SMS         256u

static __host__ __device__ __forceinline__ uint32_t pattern_word(uint32_t idx, uint32_t seed)
{
    uint32_t x = idx * 2654435761u ^ seed;
    x ^= x >> 16;
    x *= 2246822519u;
    x ^= x >> 13;
    return x;
}

static __host__ __device__ __forceinline__ uint64_t mix64(uint64_t acc, uint32_t v)
{
    acc ^= (uint64_t)v + 0x9e3779b97f4a7c15ULL + (acc << 6) + (acc >> 2);
    return acc;
}

template <uint32_t NWORDS>
__global__ void k_high_lmem(uint32_t seed, uint32_t stride_words, uint64_t *out_checksum, uint32_t *out_mismatches)
{
    uint32_t buf[NWORDS];
    uint32_t i;

    if (threadIdx.x != 0 || blockIdx.x != 0) return;

    // Write head, strided 4 KiB page samples across the entire array, and tail
    for (i = 0; i < 256u; ++i) {
        buf[i] = pattern_word(i, seed);
    }
    for (i = 256u; i < NWORDS - 256u; i += stride_words) {
        uint32_t idx = i + ((seed ^ i) & 63u);
        if (idx >= NWORDS - 256u) idx = NWORDS - 257u;
        buf[idx] = pattern_word(idx, seed);
    }
    for (i = NWORDS - 256u; i < NWORDS; ++i) {
        buf[i] = pattern_word(i, seed);
    }

    // Verify all written locations and accumulate checksum
    uint64_t acc = 0xcbf29ce484222325ULL;
    uint32_t bad = 0u;
    for (i = 0; i < 256u; ++i) {
        uint32_t got = buf[i];
        if (got != pattern_word(i, seed)) ++bad;
        acc = mix64(acc, got);
    }
    for (i = 256u; i < NWORDS - 256u; i += stride_words) {
        uint32_t idx = i + ((seed ^ i) & 63u);
        if (idx >= NWORDS - 256u) idx = NWORDS - 257u;
        uint32_t got = buf[idx];
        if (got != pattern_word(idx, seed)) ++bad;
        acc = mix64(acc, got);
    }
    for (i = NWORDS - 256u; i < NWORDS; ++i) {
        uint32_t got = buf[i];
        if (got != pattern_word(i, seed)) ++bad;
        acc = mix64(acc, got);
    }

    *out_checksum = acc;
    *out_mismatches = bad;
}

__global__ void k_normal_full_gpu(uint32_t *out_vals, uint32_t *sm_counts, uint32_t salt)
{
    uint32_t tid = blockIdx.x * blockDim.x + threadIdx.x;
    if (tid < NORMAL_TOTAL) {
        out_vals[tid] = tid * 3u + 7u + salt;
    }
    if (threadIdx.x == 0) {
        unsigned int smid = 0;
        asm volatile("mov.u32 %0, %%smid;" : "=r"(smid));
        if (smid < MAX_SMS) {
            atomicAdd(&sm_counts[smid], 1u);
        }
    }
}

static uint64_t expected_checksum(uint32_t nwords, uint32_t seed, uint32_t stride_words)
{
    uint64_t acc = 0xcbf29ce484222325ULL;
    uint32_t i;
    for (i = 0; i < 256u; ++i) acc = mix64(acc, pattern_word(i, seed));
    for (i = 256u; i < nwords - 256u; i += stride_words) {
        uint32_t idx = i + ((seed ^ i) & 63u);
        if (idx >= nwords - 256u) idx = nwords - 257u;
        acc = mix64(acc, pattern_word(idx, seed));
    }
    for (i = nwords - 256u; i < nwords; ++i) acc = mix64(acc, pattern_word(i, seed));
    return acc;
}

static int check_cuda(cudaError_t err, const char *what)
{
    if (err != cudaSuccess) {
        fprintf(stderr, "CUDA ERROR at %s: %s (%d)\n", what, cudaGetErrorString(err), (int)err);
        return 0;
    }
    return 1;
}

static int verify_normal_restore(
    const cudaDeviceProp &prop,
    uint32_t *d_vals,
    uint32_t *d_sms,
    uint32_t *h_vals,
    uint32_t salt,
    const char *label)
{
    uint32_t h_sms[MAX_SMS];
    if (!check_cuda(cudaMemset(d_sms, 0, MAX_SMS * sizeof(uint32_t)), "memset d_sms")) return 0;
    k_normal_full_gpu<<<NORMAL_BLOCKS, NORMAL_THREADS>>>(d_vals, d_sms, salt);
    if (!check_cuda(cudaGetLastError(), "k_normal_full_gpu launch")) return 0;
    if (!check_cuda(cudaDeviceSynchronize(), "k_normal_full_gpu sync")) return 0;
    if (!check_cuda(cudaMemcpy(h_vals, d_vals, NORMAL_TOTAL * sizeof(uint32_t), cudaMemcpyDeviceToHost), "D2H vals")) return 0;
    if (!check_cuda(cudaMemcpy(h_sms, d_sms, MAX_SMS * sizeof(uint32_t), cudaMemcpyDeviceToHost), "D2H sms")) return 0;

    uint32_t val_bad = 0;
    for (uint32_t i = 0; i < NORMAL_TOTAL; ++i) {
        if (h_vals[i] != i * 3u + 7u + salt) ++val_bad;
    }
    uint32_t distinct_sms = 0;
    for (uint32_t s = 0; s < MAX_SMS; ++s) {
        if (h_sms[s] > 0u) ++distinct_sms;
    }
    printf("[%s] Normal <<<%u,%u>>>: mismatches=%u distinct_sms=%u (hw_sms=%d)\n",
           label, NORMAL_BLOCKS, NORMAL_THREADS, val_bad, distinct_sms, prop.multiProcessorCount);
    if (val_bad != 0u || (prop.multiProcessorCount > 1 && distinct_sms <= 1u)) {
        fprintf(stderr, "FAIL: Normal full-GPU restore verification failed!\n");
        return 0;
    }
    return 1;
}

int main(int argc, char **argv)
{
    int require_16m = 0; int try_16m = 0;
    for (int a = 1; a < argc; ++a) {
        if (strcmp(argv[a], "--require-16m") == 0) { require_16m = 1; try_16m = 1; } else if (strcmp(argv[a], "--try-16m") == 0) { try_16m = 1; }
    }

    cudaDeviceProp prop;
    if (!check_cuda(cudaGetDeviceProperties(&prop, 0), "cudaGetDeviceProperties")) return 1;
    printf("Device 0: %s (SMs=%d, VRAM=%.2f GiB)\n",
           prop.name, prop.multiProcessorCount, (double)prop.totalGlobalMem / (1024.0 * 1024.0 * 1024.0));

    uint64_t *d_csum = NULL;
    uint32_t *d_bad = NULL;
    uint32_t *d_vals = NULL;
    uint32_t *d_sms = NULL;
    if (!check_cuda(cudaMalloc(&d_csum, sizeof(uint64_t)), "cudaMalloc d_csum")) return 1;
    if (!check_cuda(cudaMalloc(&d_bad, sizeof(uint32_t)), "cudaMalloc d_bad")) return 1;
    if (!check_cuda(cudaMalloc(&d_vals, NORMAL_TOTAL * sizeof(uint32_t)), "cudaMalloc d_vals")) return 1;
    if (!check_cuda(cudaMalloc(&d_sms, MAX_SMS * sizeof(uint32_t)), "cudaMalloc d_sms")) return 1;

    uint32_t *h_vals = (uint32_t *)malloc(NORMAL_TOTAL * sizeof(uint32_t));
    if (!h_vals) return 1;

    const uint32_t stride_words = 1024u; // 4 KiB page stride

    // Phase 1: 508 KiB/thread (~61 GiB unthrottled on 41 TPCs; valid on both Native 621.47 and GCL6 v3.4.0)
    {
        uint32_t seed = 0x13579bdfu;
        uint64_t exp_csum = expected_checksum(LMEM_508K_WORDS, seed, stride_words);
        uint64_t got_csum = 0;
        uint32_t got_bad = 0xffffffffu;
        k_high_lmem<LMEM_508K_WORDS><<<1, 1>>>(seed, stride_words, d_csum, d_bad);
        if (!check_cuda(cudaGetLastError(), "k_high_lmem_508k launch")) return 1;
        if (!check_cuda(cudaDeviceSynchronize(), "k_high_lmem_508k sync")) return 1;
        if (!check_cuda(cudaMemcpy(&got_csum, d_csum, sizeof(got_csum), cudaMemcpyDeviceToHost), "D2H csum")) return 1;
        if (!check_cuda(cudaMemcpy(&got_bad, d_bad, sizeof(got_bad), cudaMemcpyDeviceToHost), "D2H bad")) return 1;
        printf("[508 KiB] High-LMEM <<<1,1>>>: mismatches=%u checksum=0x%016llx (exp=0x%016llx)\n",
               got_bad, (unsigned long long)got_csum, (unsigned long long)exp_csum);
        if (got_bad != 0u || got_csum != exp_csum) {
            fprintf(stderr, "FAIL: 508 KiB High-LMEM checksum mismatch!\n");
            return 2;
        }
        if (!verify_normal_restore(prop, d_vals, d_sms, h_vals, 17u, "Post-508K")) return 3;
    }

    // Phase 2: 16 MiB/thread (opt-in via --try-16m/--require-16m; exceeds Ampere 512 KiB stack ceiling)
    if (try_16m) {
        uint32_t seed = 0x2468ace0u;
        uint64_t exp_csum = expected_checksum(LMEM_16M_WORDS, seed, stride_words);
        uint64_t got_csum = 0;
        uint32_t got_bad = 0xffffffffu;
        k_high_lmem<LMEM_16M_WORDS><<<1, 1>>>(seed, stride_words, d_csum, d_bad);
        cudaError_t err = cudaGetLastError();
        if (err == cudaErrorInvalidValue && !require_16m) {
            printf("[16 MiB] Driver returned cudaErrorInvalidValue (expected on Native NVIDIA 512 KiB stack cap; pass --require-16m on GCL6 v3.4.0)\n");
        } else {
            if (!check_cuda(err, "k_high_lmem_16m launch")) return 4;
            if (!check_cuda(cudaDeviceSynchronize(), "k_high_lmem_16m sync")) return 4;
            if (!check_cuda(cudaMemcpy(&got_csum, d_csum, sizeof(got_csum), cudaMemcpyDeviceToHost), "D2H csum 16m")) return 4;
            if (!check_cuda(cudaMemcpy(&got_bad, d_bad, sizeof(got_bad), cudaMemcpyDeviceToHost), "D2H bad 16m")) return 4;
            printf("[16 MiB] High-LMEM <<<1,1>>>: mismatches=%u checksum=0x%016llx (exp=0x%016llx)\n",
                   got_bad, (unsigned long long)got_csum, (unsigned long long)exp_csum);
            if (got_bad != 0u || got_csum != exp_csum) {
                fprintf(stderr, "FAIL: 16 MiB High-LMEM checksum mismatch!\n");
                return 5;
            }
            if (!verify_normal_restore(prop, d_vals, d_sms, h_vals, 118u, "Post-16M")) return 6;
        }
    }

    free(h_vals);
    cudaFree(d_sms);
    cudaFree(d_vals);
    cudaFree(d_bad);
    cudaFree(d_csum);
    printf("PASS: test_high_lmem\n");
    return 0;
}
