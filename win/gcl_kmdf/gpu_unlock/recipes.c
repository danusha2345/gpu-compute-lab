// SPDX-License-Identifier: GPL-2.0-only
#include "recipes.h"
#include "registers.h"
#include "../../../kernel/gcl_rs.h"

/* GA102 re-entrant call table. The Booter dispatches the frame RET into
 * these gadgets and performs the privileged writes from the value/address
 * slots. Offsets are relative to the signature image, not to BAR0. */
static const struct gu_payload_word ga102_words[] = {
	{ 0x1100, 0x00000007 },
	{ 0xf93c, 0x00006140 },	/* 0x686 pop: r3 canary pointer, write 1 */
	{ 0xf950, 0x00001110 },	/* write 1: r0=address, r1=value */
	{ 0xf954, 0x00006140 },	/* frame 1: r3 for write 2 */
	{ 0xf968, 0x00001110 },	/* frame 1: ret -> write 2 */
	{ 0xf96c, 0x00006140 },	/* frame 2: r3 for write 3 */
	{ 0xf980, 0x00001110 },	/* frame 2: ret -> write 3 */
	{ 0xf984, 0x00006140 },	/* frame 3: r3 for write 4 */
	{ 0xf998, 0x00001110 },	/* frame 3: ret -> write 4 */
	{ 0xf99c, 0x00006140 },	/* frame 4: r3 for write 5 */
	{ 0xf9b0, 0x00001110 },	/* frame 4: ret -> write 5 */
	{ 0xf9b4, 0x00006140 },	/* frame 5: r3 for write 6 */
	{ 0xf9c8, 0x00001110 },	/* frame 5: ret -> write 6 */
	{ 0xf9cc, 0x00006140 },	/* frame 6: r3 (unused by cleanup) */
	{ 0xf9d8, 0x00000003 },	/* frame 6: r0 = 3 for 0xd52 */
	{ 0xf9e0, 0x0000576b },	/* frame 6: ret -> SE/CSB handshake */
	{ 0xf9e4, 0x000084c8 },	/* cleanup: r10 = r0 = 3, ret 0xd52 */
	{ 0xf9f0, 0x00000d52 },	/* cleanup: final pass */
	{ 0xf9f4, 0x000081ee },	/* HS clean exit */
};
static const struct gu_payload_slot ga102_slots[] = {
	{ 0xf944, 0xf948 },
	{ 0xf95c, 0xf960 },
	{ 0xf974, 0xf978 },
	{ 0xf98c, 0xf990 },
	{ 0xf9a4, 0xf9a8 },
	{ 0xf9bc, 0xf9c0 },
};
#define GU_PAYLOAD_V67(label) {					\
	.name = label,						\
	.size = 0xfa00,						\
	.fill = 0x0000019c,					\
	.slots = ga102_slots,				\
	.writes = sizeof(ga102_slots) / sizeof(ga102_slots[0]), \
	.words = ga102_words,				\
	.word_count = sizeof(ga102_words) / sizeof(ga102_words[0]), \
	.completion = GU_PAYLOAD_HALT_RESET_PLM,		\
}

static const struct gu_payload ga102_v67 = GU_PAYLOAD_V67("ga102-v67");
static const struct gu_payload ga100_v67 = GU_PAYLOAD_V67("ga100-v67");

static const struct gu_payload_slot ad102_v67_slots[] = {
	{ 0xf944, 0xf948 },
	{ 0xf95c, 0xf960 },
	{ 0xf974, 0xf978 },
	{ 0xf98c, 0xf990 },
	{ 0xf9a4, 0xf9a8 },
	{ 0xf9bc, 0xf9c0 },
};
static const struct gu_payload_word ad102_v67_words[] = {
	{ 0x1100, 0x00000007 },
	{ 0xf93c, 0x00005f50 },	/* 0x1e02 pop: r3 canary pointer, write 1 */
	{ 0xf950, 0x0000257e },	/* write 1: r0=address, r1=value */
	{ 0xf954, 0x00005f50 },	/* frame 1: r3 for write 2 */
	{ 0xf968, 0x0000257e },	/* frame 1: ret -> write 2 */
	{ 0xf96c, 0x00005f50 },	/* frame 2: r3 for write 3 */
	{ 0xf980, 0x0000257e },	/* frame 2: ret -> write 3 */
	{ 0xf984, 0x00005f50 },	/* frame 3: r3 for write 4 */
	{ 0xf998, 0x0000257e },	/* frame 3: ret -> write 4 */
	{ 0xf99c, 0x00005f50 },	/* frame 4: r3 for write 5 */
	{ 0xf9b0, 0x0000257e },	/* frame 4: ret -> write 5 */
	{ 0xf9b4, 0x00005f50 },	/* frame 5: r3 for write 6 */
	{ 0xf9c8, 0x0000257e },	/* frame 5: ret -> write 6 */
	{ 0xf9cc, 0x00005f50 },	/* frame 6: r3 (unused by cleanup) */
	{ 0xf9d8, 0x67b00001 },	/* frame 6: r0 = completion marker */
	{ 0xf9e0, 0x00007a02 },	/* frame 6: ret -> marker gadget */
	{ 0xf9ec, 0x000031b5 },	/* marker gadget: publish I[0x1000] */
	{ 0xf9f0, 0x0000771e },	/* HS clean exit */
};
static const struct gu_payload ad102_v67 = {
	.name = "ad102-v67",
	.size = 0xfa00,
	.fill = 0x0000019c,
	.slots = ad102_v67_slots,
	.writes = sizeof(ad102_v67_slots) / sizeof(ad102_v67_slots[0]),
	.words = ad102_v67_words,
	.word_count = sizeof(ad102_v67_words) / sizeof(ad102_v67_words[0]),
	.completion = GU_PAYLOAD_HALT_RESET_PLM_MARKER,
	.marker = 0x67b00001,
};

static const struct gu_payload_slot tu102_slots[] = {
	{ 0xf940, 0xf944 },
	{ 0xf958, 0xf95c },
	{ 0xf970, 0xf974 },
	{ 0xf988, 0xf98c },
	{ 0xf9a0, 0xf9a4 },
	{ 0xf9b8, 0xf9bc },
};
static const struct gu_payload_word tu102_words[] = {
	{ 0x1100, 0x00000007 },
	{ 0xf938, 0x00006140 },	/* 0x10b9 pop: r3 canary pointer, write 1 */
	{ 0xf94c, 0x000010b9 },	/* write 1: r0=address, r1=value */
	{ 0xf950, 0x00006140 },	/* frame 1: r3 for write 2 */
	{ 0xf964, 0x000010b9 },	/* frame 1: ret -> write 2 */
	{ 0xf968, 0x00006140 },	/* frame 2: r3 for write 3 */
	{ 0xf97c, 0x000010b9 },	/* frame 2: ret -> write 3 */
	{ 0xf980, 0x00006140 },	/* frame 3: r3 for write 4 */
	{ 0xf994, 0x000010b9 },	/* frame 3: ret -> write 4 */
	{ 0xf998, 0x00006140 },	/* frame 4: r3 for write 5 */
	{ 0xf9ac, 0x000010b9 },	/* frame 4: ret -> write 5 */
	{ 0xf9b0, 0x00006140 },	/* frame 5: r3 for write 6 */
	{ 0xf9c4, 0x000010b9 },	/* frame 5: ret -> write 6 */
	{ 0xf9c8, 0x00006140 },	/* frame 6: r3 (unused by cleanup) */
	{ 0xf9d4, 0x00000003 },	/* frame 6: r0 = 3 for 0xccb */
	{ 0xf9dc, 0x00006521 },	/* frame 6: ret -> SE/CSB handshake */
	{ 0xf9e0, 0x00007f27 },	/* cleanup gadget */
	{ 0xf9ec, 0x00000ccb },	/* cleanup: final pass */
	{ 0xf9f0, 0x00007ea4 },	/* HS clean exit */
};
static const struct gu_payload tu102_v67 = {
	.name = "tu102-v67",
	.size = 0xfa00,
	.fill = 0x000004a7,
	.slots = tu102_slots,
	.writes = sizeof(tu102_slots) / sizeof(tu102_slots[0]),
	.words = tu102_words,
	.word_count = sizeof(tu102_words) / sizeof(tu102_words[0]),
	.completion = GU_PAYLOAD_HALT_RESET_PLM_ZERO,
};

static const struct gu_reg_write tu102_plm[] = {
	{ GU_WPR_CFG_PLM_OFFSET,    0xfffff0ff },
	{ GU_TU102_FEAT_PLM_OFFSET, 0xffffffff },
};
static const struct gu_reg_write tu102_selectors[] = {
	{ GU_TU102_FEAT_SS0_OFFSET, GU_SS0_UNLOCK },
	{ GU_TU102_FEAT_SS1_OFFSET, GU_SS1_UNLOCK },
};

static const struct gu_reg_write ad102_plm[] = {
	{ GU_WPR_CFG_PLM_OFFSET,	0xfffff0ff },
	{ GU_FBPA_PLM_OFFSET,		0xffffffff, 0xffffff0f, true },
	{ GU_WPR_PLM_OFFSET, 		0xffffffff },
	{ GU_FEAT_PLM_OFFSET, 		0xffffffff },
};

static const struct gu_reg_write ga10x_plm[] = {
	{ GU_WPR_CFG_PLM_OFFSET, 	0xfffff0ff },
	{ GU_FEAT_PLM_OFFSET,    	0xffffffff },
};

static const struct gu_reg_write ga100_plm[] = {
	{ GU_WPR_CFG_PLM_OFFSET,   	0xfffff0ff },
	{ GU_FBPA_PLM_OFFSET,      	0xffffffff },
	{ GU_WPR_PLM_OFFSET,       	0xffffffff },
	{ GU_FEAT_PLM_OFFSET,      	0xffffffff },
	{ GU_XVE_PLM_OFFSET,       	0xffffffff },
	{ GU_XVE_B_PLM_OFFSET,     	0xffffffff },
	{ GU_XVE_C_PLM_OFFSET,     	0xffffffff },
	{ GU_FEAT2_PLM_OFFSET,     	0xffffffff },
	{ GU_OPT_PLM_OFFSET,       	0xffffffff },
	{ GU_RECONFIG_PLM_OFFSET,  	0xffffffff },
	{ GU_PJTAG_PLM_OFFSET,     	0xffffffff },
	{ GU_PJTAG_SEC_PLM_OFFSET, 	0xffffffff },
};

static const struct gu_reg_write selectors[] = {
	{ GU_FEAT_SS0_OFFSET, GU_SS0_UNLOCK },
	{ GU_FEAT_SS1_OFFSET, GU_SS1_UNLOCK },
};

static const struct gu_booter sec2_ga100 = {
	.file = GU_FW_BOOTER_GA100,
	.launch = GU_SEC2_DIRECT,
	.payload = &ga100_v67,
	.expect = {
		.image_size = 60160,
		.num_sigs = 1,
		.sig_bytes = 384,
		.os_data_off = 34560,
		.os_data_size = 25600,
		.app_code_size = 34304,
		.patch_loc = 35072,
		.ucode_id = 3,
	},
};
static const struct gu_booter sec2_ga102 = {
	.file = GU_FW_BOOTER_GA102,
	.launch = GU_SEC2_HS,
	.payload = &ga102_v67,
	.expect = {
		.image_size = 60416,
		.num_sigs = 2,
		.sig_bytes = 768,
		.os_data_off = 35328,
		.os_data_size = 25088,
		.app_code_size = 35072,
		.patch_loc = 35344,
		.ucode_id = 3,
	},
};
static const struct gu_booter sec2_ad102 = {
	.file = GU_FW_BOOTER_AD102,
	.launch = GU_SEC2_HS,
	.payload = &ad102_v67,
	.expect = {
		.image_size = 0xde00,
		.num_sigs = 2,
		.sig_bytes = 768,
		.os_data_off = 0x7e00,
		.os_data_size = 0x6000,
		.app_code_size = 0x7d00,
		.patch_loc = 0x7e10,
		.ucode_id = 3,
	},
};
static const struct gu_booter sec2_tu102 = {
	.file = GU_FW_BOOTER_TU102,
	.launch = GU_SEC2_DIRECT,
	.payload = &tu102_v67,
	.expect = {
		.image_size = 59136,
		.num_sigs = 1,
		.sig_bytes = 16,
		.os_data_off = 34048,
		.os_data_size = 25088,
		.app_code_size = 33792,
		.patch_loc = 34560,
		.ucode_id = 13,
	},
};

static const struct gu_fw_desc ga100_fw = {
	.gsp = GU_FW_GSP_GA100,
	.boot = GU_FW_BOOT_GA100,
	.desc = GU_FW_DESC_GA100,
	.signature_section = ".fwsignature_ga100",
	.boot_size = 4096,
};
static const struct gu_fw_desc ga10x_fw = {
	.gsp = GU_FW_GSP_GA10X,
	.boot = GU_FW_BOOT_GA102,
	.desc = GU_FW_DESC_GA102,
	.signature_section = ".fwsignature_ga10x",
	.boot_size = 24576,
};
static const struct gu_fw_desc ad102_fw = {
	.gsp = GU_FW_GSP_GA10X,
	.boot = GU_FW_BOOT_AD102,
	.desc = GU_FW_DESC_AD102,
	.signature_section = ".fwsignature_ad10x",
	.boot_size = 36864,
};
static const struct gu_fw_desc tu102_fw = {
	.gsp = GU_FW_GSP_GA100,
	.boot = GU_FW_BOOT_TU102,
	.desc = GU_FW_DESC_TU102,
	.signature_section = ".fwsignature_tu10x",
	.boot_size = 4096,
};

static const struct gu_family ga100 = {
	.name = "GA100",
	.privileged = GU_WRITE_TABLE(ga100_plm),
	.host = GU_WRITE_TABLE(selectors),
	.fw = &ga100_fw,
	.booter = &sec2_ga100,
	.loader = GU_FW_LOADER,
	.fwsec_version = 2,
	.feat_plm = GU_FEAT_PLM_OFFSET,
	.feat_ss0 = GU_FEAT_SS0_OFFSET,
	.feat_ss1 = GU_FEAT_SS1_OFFSET,
};
static const struct gu_family ga10x = {
	.name = "GA102/GA103/GA104/GA106",
	.privileged = GU_WRITE_TABLE(ga10x_plm),
	.host = GU_WRITE_TABLE(selectors),
	.fw = &ga10x_fw,
	.booter = &sec2_ga102,
	.loader = NULL,
	.fwsec_version = 3,
	.feat_plm = GU_FEAT_PLM_OFFSET,
	.feat_ss0 = GU_FEAT_SS0_OFFSET,
	.feat_ss1 = GU_FEAT_SS1_OFFSET,
};
static const struct gu_family ad10x = {
	.name = "AD102/AD103/AD104/AD106/AD107",
	.privileged = GU_WRITE_TABLE(ad102_plm),
	.host = GU_WRITE_TABLE(selectors),
	.fw = &ad102_fw,
	.booter = &sec2_ad102,
	.loader = NULL,
	.fwsec_version = 3,
	.feat_plm = GU_FEAT_PLM_OFFSET,
	.feat_ss0 = GU_FEAT_SS0_OFFSET,
	.feat_ss1 = GU_FEAT_SS1_OFFSET,
};
static const struct gu_family tu102 = {
	.name = "TU102/TU104/TU106",
	.privileged = GU_WRITE_TABLE(tu102_plm),
	.host = GU_WRITE_TABLE(tu102_selectors),
	.fw = &tu102_fw,
	.booter = &sec2_tu102,
	.loader = GU_FW_SEC2_BL_TU102,
	.fwsec_version = 2,
	.feat_plm = GU_TU102_FEAT_PLM_OFFSET,
	.feat_ss0 = GU_TU102_FEAT_SS0_OFFSET,
	.feat_ss1 = GU_TU102_FEAT_SS1_OFFSET,
	.turing_layout = true,
};

static const struct gu_family *gu_family_from_rs_id(u32 family_id)
{
	switch (family_id) {
	case GCL_RS_UNLOCK_FAMILY_TU102:
		return &tu102;
	case GCL_RS_UNLOCK_FAMILY_GA100:
		return &ga100;
	case GCL_RS_UNLOCK_FAMILY_GA10X:
		return &ga10x;
	case GCL_RS_UNLOCK_FAMILY_AD10X:
		return &ad10x;
	default:
		return NULL;
	}
}

/* Slot cache indexed by Rust `card_index` so `gu_card_find()` returns a stable
 * pointer without duplicating the PCI device ID table in C. */
static struct gu_card gu_card_slots[GCL_RS_UNLOCK_MAX_CARDS];

const struct gu_card *gu_card_find(u16 device)
{
	struct gcl_rs_unlock_card rec;
	const struct gu_family *fam;
	struct gu_card *slot;

	if (!gcl_rs_unlock_find_card(device, &rec))
		return NULL;
	if (!rec.supported || rec.card_index >= GCL_RS_UNLOCK_MAX_CARDS)
		return NULL;
	fam = gu_family_from_rs_id(rec.family_id);
	if (!fam)
		return NULL;

	slot = &gu_card_slots[rec.card_index];
	if (!slot->family) {
		slot->device = rec.device;
		slot->chip = rec.chip;
		wmb();
		slot->family = fam;
	}
	return slot;
}
