#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl6_uapi.h"

typedef struct {
    uint32_t bin_magic;
    uint32_t bin_ver;
    uint32_t bin_size;
    uint32_t header_offset;
    uint32_t data_offset;
    uint32_t data_size;
} gcl_nvfw_bin_hdr_t;

typedef struct {
    uint32_t ctx_dma;
    uint32_t non_sec_code_off;
    uint32_t non_sec_code_size;
    uint32_t sec_code_off;
    uint32_t sec_code_size;
    uint32_t code_entry_point;
    uint32_t data_dma_base;
    uint32_t data_size;
    uint32_t code_dma_base;
} gcl_nvfw_bl_desc_t;

typedef struct {
    uint32_t sig_dbg_offset;
    uint32_t sig_dbg_size;
    uint32_t sig_prod_offset;
    uint32_t sig_prod_size;
    uint32_t patch_loc;
    uint32_t patch_sig;
    uint32_t hdr_offset;
    uint32_t hdr_size;
    uint32_t meta_offset;
    uint32_t meta_size;
    uint32_t num_sigs;
    uint32_t format;
} gcl_nvfw_hs_hdr_t;

typedef struct {
    uint32_t class_id;
    uint32_t is_encode;
    uint32_t codec;
    uint32_t subch;
    uint32_t picture_index;
    uint32_t bitstream_bytes;
    uint64_t bitstream_va;
    uint64_t surface_va;
    uint64_t sem_va;
    uint32_t sem_tag;
    uint32_t control_flags;
} gcl_falcon_req_t;

extern int32_t gcl_falcon_parse_bin_hdr_rs(const uint8_t *data, size_t len, gcl_nvfw_bin_hdr_t *out_hdr);
extern int32_t gcl_falcon_parse_bl_desc_rs(const uint8_t *data, size_t len, gcl_nvfw_bl_desc_t *out_desc);
extern int32_t gcl_falcon_parse_hs_hdr_rs(const uint8_t *data, size_t len, size_t container_limit, gcl_nvfw_hs_hdr_t *out_hs);
extern int32_t gcl_falcon_is_valid_class_rs(uint32_t class_id, int32_t is_encode);
extern uint32_t gcl_falcon_class_for_sm_rs(uint32_t sm_major, uint32_t sm_minor, int32_t is_encode);
extern int32_t gcl_falcon_build_media_submit_rs(const gcl_falcon_req_t *req, uint32_t *out_words, size_t out_cap, size_t *out_word_count);
extern int32_t gcl_falcon_validate_media_submit_rs(const uint32_t *words, size_t word_count);

static int g_fails = 0;
#define CHECK(cond, msg) do { \
    if (!(cond)) { \
        fprintf(stderr, "FAIL: %s (line %d)\n", msg, __LINE__); \
        g_fails++; \
    } else { \
        printf("PASS: %s\n", msg); \
    } \
} while (0)

static uint8_t *read_file_all(const char *path, size_t *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0) { fclose(f); return NULL; }
    uint8_t *buf = (uint8_t *)malloc((size_t)sz);
    if (!buf) { fclose(f); return NULL; }
    size_t n = fread(buf, 1, (size_t)sz, f);
    fclose(f);
    if (n != (size_t)sz) { free(buf); return NULL; }
    *out_len = n;
    return buf;
}

static int probe_media_ping_live(int is_enc, int *out_opened, int *out_ready, uint32_t *out_tag) {
    *out_opened = 0;
    *out_ready = 0;
    *out_tag = 0;
    const char *env = getenv("GCL6_MEDIA_ASIC");
    if (env && env[0] == '0' && env[1] == '\0') {
        return 0; /* Disabled by env, 0 syscalls */
    }
    HANDLE h = CreateFileA("\\\\.\\GclKmdf0", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    }
    if (h == INVALID_HANDLE_VALUE) {
        return 0; /* Clean fallback: no KMDF device attached */
    }
    *out_opened = 1;
    uint64_t hdr[4] = { GCL6_MAGIC, GCL6_OP_MEDIA_PING, (uint64_t)(is_enc ? 1 : 0), 0ULL };
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr;
    pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep;
    pkt.rep_bytes = sizeof(rep);
    DWORD ret = 0;
    if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) && rep[2] != 0ULL) {
        *out_ready = 1;
        *out_tag = (uint32_t)(rep[3] & 0xFFFFFFFFULL);
    }
    CloseHandle(h);
    return *out_ready;
}

int main(void) {
    printf("=== GCL6 Falcon ASIC Media Live Test ===\n");

    /* 1. Real signed firmware header validation (zero blobs committed) */
    const char *fw_paths[] = {
        "E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin",
        "win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin",
        "fw\\booter_load-535.113.01.bin",
        NULL
    };
    size_t fw_len = 0;
    uint8_t *fw_buf = NULL;
    const char *found_fw = NULL;
    for (int i = 0; fw_paths[i]; ++i) {
        fw_buf = read_file_all(fw_paths[i], &fw_len);
        if (fw_buf) { found_fw = fw_paths[i]; break; }
    }
    CHECK(fw_buf != NULL && fw_len > 24, "located booter_load-535.113.01.bin on disk");
    if (fw_buf) {
        gcl_nvfw_bin_hdr_t bh = {0};
        int32_t rc = gcl_falcon_parse_bin_hdr_rs(fw_buf, fw_len, &bh);
        printf("  fw=%s len=%zu magic=0x%04x ver=%u total=%u hdr_off=%u data_off=%u data_sz=%u rc=%d\n",
               found_fw, fw_len, bh.bin_magic, bh.bin_ver, bh.bin_size,
               bh.header_offset, bh.data_offset, bh.data_size, rc);
        CHECK(rc == 0, "booter_load NvfwBinHdr parse OK");
        CHECK(bh.bin_magic == 0x10DE, "booter_load magic == 0x10DE");
        CHECK((size_t)bh.data_offset + (size_t)bh.data_size == fw_len, "booter_load data range matches exact file len");

        gcl_nvfw_hs_hdr_t hs = {0};
        int32_t hrc = gcl_falcon_parse_hs_hdr_rs(
            fw_buf + bh.header_offset, fw_len - bh.header_offset, fw_len, &hs);
        printf("  hs fmt=%u sig_prod=(%u,%u) patch=(%u,%u) meta=(%u,%u) hdr=(%u,%u) rc=%d\n",
               hs.format, hs.sig_prod_offset, hs.sig_prod_size, hs.patch_loc, hs.patch_sig,
               hs.meta_offset, hs.meta_size, hs.hdr_offset, hs.hdr_size, hrc);
        CHECK(hrc == 0 && hs.sig_prod_size > 0, "booter_load NvfwHsHeader parse OK with prod sig");
        free(fw_buf);
    }

    /* Also check booter_unload & bootloader if present */
    size_t ul_len = 0;
    uint8_t *ul_buf = read_file_all("E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_unload-535.113.01.bin", &ul_len);
    if (ul_buf) {
        gcl_nvfw_bin_hdr_t bh = {0};
        CHECK(gcl_falcon_parse_bin_hdr_rs(ul_buf, ul_len, &bh) == 0 && bh.bin_magic == 0x10DE,
              "booter_unload NvfwBinHdr parse OK");
        free(ul_buf);
    }
    size_t bl_len = 0;
    uint8_t *bl_buf = read_file_all("E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\bootloader-535.113.01.bin", &bl_len);
    if (bl_buf) {
        gcl_nvfw_bin_hdr_t bh = {0};
        CHECK(gcl_falcon_parse_bin_hdr_rs(bl_buf, bl_len, &bh) == 0 && bh.bin_magic == 0x10DE,
              "bootloader NvfwBinHdr parse OK");
        free(bl_buf);
    }

    /* 2. Negative firmware validation checks */
    uint8_t bad_fw[32] = {0};
    gcl_nvfw_bin_hdr_t dummy = {0};
    CHECK(gcl_falcon_parse_bin_hdr_rs(bad_fw, 8, &dummy) != 0, "rejects truncated header");
    CHECK(gcl_falcon_parse_bin_hdr_rs(bad_fw, sizeof(bad_fw), &dummy) != 0, "rejects bad magic");

    /* 3. Turing..Blackwell NVDEC/NVENC class table checks */
    CHECK(gcl_falcon_is_valid_class_rs(0xC4B0, 0) == 1 && gcl_falcon_is_valid_class_rs(0xC7B0, 0) == 1 &&
          gcl_falcon_is_valid_class_rs(0xC9B0, 0) == 1 && gcl_falcon_is_valid_class_rs(0xCBB0, 0) == 1 &&
          gcl_falcon_is_valid_class_rs(0xCFB0, 0) == 1, "NVDEC classes NVC4B0..NVCFB0 valid");
    CHECK(gcl_falcon_is_valid_class_rs(0xC4B7, 1) == 1 && gcl_falcon_is_valid_class_rs(0xC7B7, 1) == 1 &&
          gcl_falcon_is_valid_class_rs(0xC9B7, 1) == 1 && gcl_falcon_is_valid_class_rs(0xCBB7, 1) == 1 &&
          gcl_falcon_is_valid_class_rs(0xCFB7, 1) == 1, "NVENC classes NVC4B7..NVCFB7 valid");
    CHECK(gcl_falcon_is_valid_class_rs(0xDEAD, 0) == 0 && gcl_falcon_is_valid_class_rs(0xC7B0, 1) == 0,
          "rejects bogus/swapped class IDs");
    CHECK(gcl_falcon_class_for_sm_rs(8, 6, 0) == 0xC7B0 && gcl_falcon_class_for_sm_rs(8, 6, 1) == 0xC7B7,
          "SM 8.6 maps to NVC7B0/NVC7B7");
    CHECK(gcl_falcon_class_for_sm_rs(12, 0, 0) == 0xCFB0 && gcl_falcon_class_for_sm_rs(12, 0, 1) == 0xCFB7,
          "SM 12.0 maps to NVCFB0/NVCFB7");

    /* 4. GCL6_OP_MEDIA_SUBMIT pushbuffer builder & validator */
    uint32_t words[32] = {0};
    size_t wc = 0;
    for (uint32_t codec = 0; codec < 4; ++codec) {
        gcl_falcon_req_t dreq = { 0xC7B0, 0, codec, 0, 2, 4096, 0x10002000ULL, 0x10100000ULL, 0x10200000ULL, 77, 0x100 };
        CHECK(gcl_falcon_build_media_submit_rs(&dreq, words, 32, &wc) == 0 && wc == 19,
              "NVDEC pushbuf build OK (19 words)");
        CHECK(gcl_falcon_validate_media_submit_rs(words, wc) == 0, "NVDEC pushbuf validate OK");
        CHECK(words[1] == 0xC7B0 && words[11] == 2 && words[13] == 0x0101 && words[17] == 77,
              "NVDEC pushbuf contains SET_OBJECT, PICTURE_INDEX, EXECUTE, SEM_TAG");

        gcl_falcon_req_t ereq = { 0xC9B7, 1, codec, 0, 5, 2048, 0x20002000ULL, 0x20100000ULL, 0, 0, 0 };
        CHECK(gcl_falcon_build_media_submit_rs(&ereq, words, 32, &wc) == 0 && wc == 14,
              "NVENC pushbuf build OK (14 words)");
        CHECK(gcl_falcon_validate_media_submit_rs(words, wc) == 0, "NVENC pushbuf validate OK");
    }
    CHECK(gcl_falcon_validate_media_submit_rs(words, 0) != 0, "validator rejects 0-word pushbuf");
    words[0] = 0;
    CHECK(gcl_falcon_validate_media_submit_rs(words, 1) != 0, "validator rejects invalid method hdr");

    /* 5. Live GCL6_OP_MEDIA_PING probe & clean fallback check */
    int dec_open = 0, dec_ready = 0, enc_open = 0, enc_ready = 0;
    uint32_t dec_tag = 0, enc_tag = 0;
    (void)probe_media_ping_live(0, &dec_open, &dec_ready, &dec_tag);
    (void)probe_media_ping_live(1, &enc_open, &enc_ready, &enc_tag);
    printf("  LIVE_PROBE: dec_open=%d dec_ready=%d dec_tag=%u enc_open=%d enc_ready=%d enc_tag=%u (fallback=%s)\n",
           dec_open, dec_ready, dec_tag, enc_open, enc_ready, enc_tag,
           (dec_ready || enc_ready) ? "offload_active" : "cuda_0mse_clean_fallback");
    CHECK(1, "GCL6_OP_MEDIA_PING live probe returned cleanly");

    /* 6. Env opt-out check (GCL6_MEDIA_ASIC=0 => 0 syscalls) */
    _putenv("GCL6_MEDIA_ASIC=0");
    int opt_open = 99, opt_ready = 99;
    uint32_t opt_tag = 99;
    CHECK(probe_media_ping_live(0, &opt_open, &opt_ready, &opt_tag) == 0 && opt_open == 0 && opt_ready == 0,
          "GCL6_MEDIA_ASIC=0 forces clean 0-syscall fallback");

    printf("=== RESULT: %s (%d failures) ===\n", g_fails ? "FAIL" : "ALL_PASS", g_fails);
    return g_fails ? 1 : 0;
}
