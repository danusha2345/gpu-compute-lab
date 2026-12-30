//! Relocatable object file emitters:
//! - Windows x64 COFF `.obj` (verified with MSVC `dumpbin /headers /symbols`)
//! - Linux x86-64 ELF64 `.o` (verified with `readelf` / `objdump` / `nm`)

#[derive(Clone, Debug)]
pub struct ObjSymbol {
    pub name: String,
    pub offset: u32,
    pub size: u32,
    pub is_pub: bool,
}

/// Emit a valid Windows x64 relocatable COFF `.obj` containing `.text` and symbol table.
pub fn emit_coff_x64(text_bytes: &[u8], symbols: &[ObjSymbol]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + text_bytes.len() + (symbols.len() + 1) * 24 + 256);

    // Layout:
    //   0..20             : IMAGE_FILE_HEADER
    //   20..60            : IMAGE_SECTION_HEADER (.text)
    //   60..60+text_len   : .text raw data
    //   symtab_off..      : IMAGE_SYMBOL entries (1 section sym + N function syms)
    //   strtab_off..      : COFF string table (u32 size + NUL-terminated names)
    let text_off: u32 = 60;
    let text_len: u32 = text_bytes.len() as u32;
    let symtab_off: u32 = text_off + text_len;
    let num_symbols: u32 = 1 + symbols.len() as u32;

    // 1. IMAGE_FILE_HEADER (20 bytes)
    out.extend_from_slice(&0x8664u16.to_le_bytes()); // Machine: AMD64
    out.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections: 1
    out.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    out.extend_from_slice(&symtab_off.to_le_bytes()); // PointerToSymbolTable
    out.extend_from_slice(&num_symbols.to_le_bytes()); // NumberOfSymbols
    out.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    out.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // 2. IMAGE_SECTION_HEADER (40 bytes) for `.text`
    out.extend_from_slice(b".text\0\0\0");
    out.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    out.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    out.extend_from_slice(&text_len.to_le_bytes()); // SizeOfRawData
    out.extend_from_slice(&text_off.to_le_bytes()); // PointerToRawData
    out.extend_from_slice(&0u32.to_le_bytes()); // PointerToRelocations
    out.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    out.extend_from_slice(&0u16.to_le_bytes()); // NumberOfRelocations
    out.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    // IMAGE_SCN_CNT_CODE | IMAGE_SCN_ALIGN_16BYTES | IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_READ
    out.extend_from_slice(&0x6050_0020u32.to_le_bytes());

    // 3. Raw `.text` section bytes
    out.extend_from_slice(text_bytes);

    // 4. Symbol table + String table
    let mut strtab = Vec::new();
    strtab.extend_from_slice(&0u32.to_le_bytes()); // placeholder for total string table length

    // Section symbol `.text` (18 bytes)
    out.extend_from_slice(b".text\0\0\0");
    out.extend_from_slice(&0u32.to_le_bytes()); // Value
    out.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    out.extend_from_slice(&0u16.to_le_bytes()); // Type
    out.push(3u8); // StorageClass = IMAGE_SYM_CLASS_STATIC
    out.push(0u8); // NumberOfAuxSymbols

    for sym in symbols {
        let nb = sym.name.as_bytes();
        if nb.len() <= 8 {
            let mut slot = [0u8; 8];
            slot[..nb.len()].copy_from_slice(nb);
            out.extend_from_slice(&slot);
        } else {
            let str_off = strtab.len() as u32;
            strtab.extend_from_slice(nb);
            strtab.push(0);
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&str_off.to_le_bytes());
        }
        out.extend_from_slice(&sym.offset.to_le_bytes()); // Value
        out.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (.text = 1)
        out.extend_from_slice(&0x0020u16.to_le_bytes()); // Type = IMAGE_SYM_DTYPE_FUNCTION (0x20)
        out.push(if sym.is_pub { 2u8 } else { 3u8 }); // EXTERNAL (2) or STATIC (3)
        out.push(0u8); // NumberOfAuxSymbols
    }

    // Patch string table size
    let strtab_size = strtab.len() as u32;
    strtab[0..4].copy_from_slice(&strtab_size.to_le_bytes());
    out.extend_from_slice(&strtab);

    out
}

/// Emit a valid Linux x86-64 relocatable ELF64 `.o` object file.
pub fn emit_elf64_x86_64(text_bytes: &[u8], symbols: &[ObjSymbol]) -> Vec<u8> {
    // Sections:
    //   0: NULL
    //   1: .text     (SHT_PROGBITS, SHF_ALLOC | SHF_EXECINSTR)
    //   2: .symtab   (SHT_SYMTAB)
    //   3: .strtab   (SHT_STRTAB)
    //   4: .shstrtab (SHT_STRTAB)
    let shstrtab: &[u8] = b"\0.text\0.symtab\0.strtab\0.shstrtab\0";
    let sh_name_text = 1u32;
    let sh_name_symtab = 7u32;
    let sh_name_strtab = 15u32;
    let sh_name_shstrtab = 23u32;

    // Build .strtab and .symtab (all STB_LOCAL must precede STB_GLOBAL)
    let mut strtab = vec![0u8];
    let mut symtab = Vec::<u8>::with_capacity((symbols.len() + 2) * 24);

    let push_sym = |buf: &mut Vec<u8>,
                    st_name: u32,
                    st_info: u8,
                    st_shndx: u16,
                    st_value: u64,
                    st_size: u64| {
        buf.extend_from_slice(&st_name.to_le_bytes());
        buf.push(st_info);
        buf.push(0u8); // st_other
        buf.extend_from_slice(&st_shndx.to_le_bytes());
        buf.extend_from_slice(&st_value.to_le_bytes());
        buf.extend_from_slice(&st_size.to_le_bytes());
    };

    // Index 0: STN_UNDEF
    push_sym(&mut symtab, 0, 0, 0, 0, 0);
    // Index 1: STT_SECTION for .text (LOCAL)
    push_sym(&mut symtab, 0, 0x03, 1, 0, 0);

    let mut local_count = 2u32;
    for sym in symbols.iter().filter(|s| !s.is_pub) {
        let name_off = strtab.len() as u32;
        strtab.extend_from_slice(sym.name.as_bytes());
        strtab.push(0);
        // STB_LOCAL (0 << 4) | STT_FUNC (2) = 0x02
        push_sym(
            &mut symtab,
            name_off,
            0x02,
            1,
            sym.offset as u64,
            sym.size as u64,
        );
        local_count += 1;
    }

    let first_global = local_count;
    for sym in symbols.iter().filter(|s| s.is_pub) {
        let name_off = strtab.len() as u32;
        strtab.extend_from_slice(sym.name.as_bytes());
        strtab.push(0);
        // STB_GLOBAL (1 << 4) | STT_FUNC (2) = 0x12
        push_sym(
            &mut symtab,
            name_off,
            0x12,
            1,
            sym.offset as u64,
            sym.size as u64,
        );
    }

    let align16 = |x: usize| (x + 15) & !15;
    let text_off = 64usize; // immediately after 64-byte ELF64 header (already 16-byte aligned)
    let symtab_off = align16(text_off + text_bytes.len());
    let strtab_off = symtab_off + symtab.len();
    let shstrtab_off = strtab_off + strtab.len();
    let shoff = (shstrtab_off + shstrtab.len() + 7) & !7;

    let mut out = Vec::with_capacity(shoff + 5 * 64);

    // ELF64 Header (64 bytes)
    out.extend_from_slice(&[
        0x7F, b'E', b'L', b'F', // magic
        2,    // ELFCLASS64
        1,    // ELFDATA2LSB
        1,    // EV_CURRENT
        0,    // ELFOSABI_NONE
        0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    out.extend_from_slice(&1u16.to_le_bytes()); // e_type = ET_REL
    out.extend_from_slice(&62u16.to_le_bytes()); // e_machine = EM_X86_64
    out.extend_from_slice(&1u32.to_le_bytes()); // e_version = EV_CURRENT
    out.extend_from_slice(&0u64.to_le_bytes()); // e_entry
    out.extend_from_slice(&0u64.to_le_bytes()); // e_phoff
    out.extend_from_slice(&(shoff as u64).to_le_bytes()); // e_shoff
    out.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    out.extend_from_slice(&64u16.to_le_bytes()); // e_ehsize
    out.extend_from_slice(&0u16.to_le_bytes()); // e_phentsize
    out.extend_from_slice(&0u16.to_le_bytes()); // e_phnum
    out.extend_from_slice(&64u16.to_le_bytes()); // e_shentsize
    out.extend_from_slice(&5u16.to_le_bytes()); // e_shnum
    out.extend_from_slice(&4u16.to_le_bytes()); // e_shstrndx = .shstrtab (4)

    // .text
    out.extend_from_slice(text_bytes);
    out.resize(symtab_off, 0u8);

    // .symtab
    out.extend_from_slice(&symtab);
    // .strtab
    out.extend_from_slice(&strtab);
    // .shstrtab
    out.extend_from_slice(shstrtab);
    out.resize(shoff, 0u8);

    let push_shdr = |buf: &mut Vec<u8>,
                     sh_name: u32,
                     sh_type: u32,
                     sh_flags: u64,
                     sh_offset: u64,
                     sh_size: u64,
                     sh_link: u32,
                     sh_info: u32,
                     sh_addralign: u64,
                     sh_entsize: u64| {
        buf.extend_from_slice(&sh_name.to_le_bytes());
        buf.extend_from_slice(&sh_type.to_le_bytes());
        buf.extend_from_slice(&sh_flags.to_le_bytes());
        buf.extend_from_slice(&0u64.to_le_bytes()); // sh_addr
        buf.extend_from_slice(&sh_offset.to_le_bytes());
        buf.extend_from_slice(&sh_size.to_le_bytes());
        buf.extend_from_slice(&sh_link.to_le_bytes());
        buf.extend_from_slice(&sh_info.to_le_bytes());
        buf.extend_from_slice(&sh_addralign.to_le_bytes());
        buf.extend_from_slice(&sh_entsize.to_le_bytes());
    };

    // 0: NULL
    push_shdr(&mut out, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    // 1: .text (SHT_PROGBITS=1, SHF_ALLOC|SHF_EXECINSTR=6)
    push_shdr(
        &mut out,
        sh_name_text,
        1,
        6,
        text_off as u64,
        text_bytes.len() as u64,
        0,
        0,
        16,
        0,
    );
    // 2: .symtab (SHT_SYMTAB=2)
    push_shdr(
        &mut out,
        sh_name_symtab,
        2,
        0,
        symtab_off as u64,
        symtab.len() as u64,
        3,
        first_global,
        8,
        24,
    );
    // 3: .strtab (SHT_STRTAB=3)
    push_shdr(
        &mut out,
        sh_name_strtab,
        3,
        0,
        strtab_off as u64,
        strtab.len() as u64,
        0,
        0,
        1,
        0,
    );
    // 4: .shstrtab (SHT_STRTAB=3)
    push_shdr(
        &mut out,
        sh_name_shstrtab,
        3,
        0,
        shstrtab_off as u64,
        shstrtab.len() as u64,
        0,
        0,
        1,
        0,
    );

    out
}
