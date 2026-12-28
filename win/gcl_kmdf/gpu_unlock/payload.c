// SPDX-License-Identifier: GPL-2.0-only
/* Signature image construction. The image is data the signed Booter reads, so
 * every offset is validated by the freestanding Rust unlock_policy module
 * before writing. */
#include "diagnostic.h"
#ifdef __KERNEL__
#include <linux/errno.h>
#else
#include <errno.h>
#endif

#include "payload.h"
#include "../../../kernel/gcl_rs.h"

#ifdef C_ASSERT
C_ASSERT(sizeof(struct gu_payload_slot) == sizeof(struct gcl_rs_unlock_payload_slot));
C_ASSERT(sizeof(struct gu_payload_word) == sizeof(struct gcl_rs_unlock_payload_word));
#endif

static void put_word(u8 *image, u32 offset, u32 value)
{
	unsigned int i;

	for (i = 0; i < 4; i++)
		image[offset + i] = value >> (8 * i);
}

int gu_payload_check(const struct gu_payload *payload)
{
	u32 rc;

	if (!payload || !payload->name)
		return GU_DIAG(-EINVAL);
	if (payload->writes > GCL_RS_UNLOCK_MAX_WRITES ||
	    payload->word_count > (GCL_RS_UNLOCK_MAX_PAYLOAD_SIZE / 4u))
		return GU_DIAG(-EINVAL);
	rc = gcl_rs_unlock_validate_payload(
		payload->size,
		(const struct gcl_rs_unlock_payload_slot *)payload->slots,
		(u32)payload->writes,
		(const struct gcl_rs_unlock_payload_word *)payload->words,
		(u32)payload->word_count);
	return rc == GCL_RS_UNLOCK_OK ? 0 : GU_DIAG(-EINVAL);
}

int gu_payload_build(const struct gu_payload *payload, u8 *image,
		     const struct gu_reg_write *writes, size_t count)
{
	u32 offset;
	size_t i;
	int ret;

	if (!image)
		return GU_DIAG(-EINVAL);
	ret = gu_payload_check(payload);
	if (ret)
		return ret;
	if (count > payload->writes || (count && !writes))
		return GU_DIAG(-EINVAL);
	for (offset = 0; offset < payload->size; offset += 4)
		put_word(image, offset, payload->fill);
	for (i = 0; i < payload->word_count; i++)
		put_word(image, payload->words[i].offset, payload->words[i].value);
	for (i = 0; i < count; i++) {
		if (payload->slots[i].value_off)
			put_word(image, payload->slots[i].value_off, writes[i].value);
		if (payload->slots[i].address_off)
			put_word(image, payload->slots[i].address_off, writes[i].addr);
	}
	return 0;
}
