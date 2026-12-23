// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ptr::null;

use iced_x86::{Decoder, DecoderOptions};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const PAGE: usize = 0x1000;
const TABLE_ROOM: usize = 0x200;
const FAR_JUMP: [u8; 6] = [0xff, 0x25, 0, 0, 0, 0];

pub(super) fn retail_image() -> (Vec<u8>, coroq_image::Image) {
    let path = std::env::var_os("COROQ_NATIVE_JOBS_TEST_IMAGE").expect("retail image path");
    let file = std::fs::read(path).expect("read retail image");
    assert_eq!(blake3::hash(&file).to_hex().as_str(), super::TITLE_IMAGE_BLAKE3);
    let info = coroq_image::Image::parse(&file).unwrap();
    (file, info)
}

pub(super) struct TitleImage {
    base: usize,
    len: usize,
    info: coroq_image::Image,
}

impl TitleImage {
    fn reserve(len: usize, sections: Vec<coroq_image::Section>) -> TitleImage {
        let len = len.next_multiple_of(PAGE);
        let base = unsafe { VirtualAlloc(null(), len + PAGE, MEM_RESERVE, PAGE_NOACCESS) } as usize;
        assert_ne!(base, 0);
        let info = coroq_image::Image {
            image_base: 0,
            entry_rva: 0,
            size_of_image: len as u32,
            stack_commit: 0,
            stack_reserve: 0,
            machine: 0,
            timestamp: 0,
            characteristics: 0,
            dll_characteristics: 0,
            subsystem: 0,
            sections,
            tls: None,
            imports: Vec::new(),
            exports: Vec::new(),
            delay_imports: Vec::new(),
            codeview: None,
            has_exception_table: false,
            has_relocations: false,
            has_load_config: false,
        };
        TitleImage { base, len, info }
    }

    fn commit(&self, start: usize, end: usize, protection: u32) {
        let first = start & !(PAGE - 1);
        let len = end.next_multiple_of(PAGE) - first;
        assert!(end <= self.len);
        assert!(!unsafe { VirtualAlloc((self.base + first) as *const _, len, MEM_COMMIT, protection) }.is_null());
    }

    pub(super) fn plain(len: usize) -> TitleImage {
        let image = Self::reserve(len, Vec::new());
        image.commit(0, len, PAGE_READWRITE);
        image
    }

    pub(super) fn with_code(parts: &[(usize, &[u8])]) -> TitleImage {
        let sections = parts
            .iter()
            .map(|(rva, code)| coroq_image::Section {
                name: ".text".to_owned(),
                characteristics: 0x6000_0020,
                rva: *rva as u32,
                file_offset: 0,
                virtual_size: code.len() as u32,
                file_size: code.len() as u32,
            })
            .collect();
        let end = parts.iter().map(|(rva, code)| rva + code.len()).max().unwrap();
        let image = Self::reserve(end, sections);
        for (rva, code) in parts {
            image.commit(*rva, rva + code.len(), PAGE_EXECUTE_READWRITE);
            image.write(*rva, code);
        }
        image
    }

    pub(super) fn retail(file: &[u8], info: &coroq_image::Image, spans: &[(usize, usize)]) -> TitleImage {
        let mut image = Self::reserve(info.size_of_image as usize, Vec::new());
        image.info = info.clone();
        for &(start, end) in spans {
            image.load(file, start, end);
            let code = image.code(start, end - start);
            let mut decoder = Decoder::with_ip(64, &code, start as u64, DecoderOptions::NONE);
            while decoder.can_decode() {
                let next = decoder.decode();
                if next.is_ip_rel_memory_operand() {
                    let at = next.ip_rel_memory_address() as usize;
                    image.load(file, at, at + TABLE_ROOM);
                }
            }
        }
        image
    }

    pub(super) fn whole(file: &[u8], info: &coroq_image::Image) -> TitleImage {
        let mut image = Self::reserve(info.size_of_image as usize, Vec::new());
        image.info = info.clone();
        image.commit(0, PAGE, PAGE_READWRITE);
        image.write(0, &file[..PAGE]);
        for section in &info.sections {
            let (start, end) = (section.rva as usize, (section.rva + section.virtual_size) as usize);
            image.commit(start, end, PAGE_READWRITE);
            image.load(file, start, end);
        }
        image
    }

    fn load(&self, file: &[u8], start: usize, end: usize) {
        let from_file = |s: &&coroq_image::Section| s.rva as usize <= start && start < (s.rva + s.file_size) as usize;
        let Some(section) = self.info.sections.iter().find(from_file) else {
            self.commit(start, end, PAGE_READWRITE);
            return;
        };
        let first = (start & !(PAGE - 1)).max(section.rva as usize);
        let end = end.next_multiple_of(PAGE).min((section.rva + section.file_size) as usize);
        let at = section.file_offset as usize + first - section.rva as usize;
        self.commit(first, end, PAGE_EXECUTE_READWRITE);
        self.write(first, &file[at..at + end - first]);
    }

    pub(super) fn write(&self, rva: usize, bytes: &[u8]) {
        assert!(rva + bytes.len() <= self.len);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.base + rva) as *mut u8, bytes.len());
            FlushInstructionCache(GetCurrentProcess(), (self.base + rva) as *const _, bytes.len());
        }
    }

    pub(super) fn base(&self) -> usize {
        self.base
    }

    pub(super) fn info(&self) -> &coroq_image::Image {
        &self.info
    }

    pub(super) fn code(&self, rva: usize, len: usize) -> Vec<u8> {
        assert!(rva + len <= self.len);
        unsafe { std::slice::from_raw_parts((self.base + rva) as *const u8, len) }.to_vec()
    }

    pub(super) fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.base as *const u8, self.len) }
    }

    pub(super) fn last<T>(&self, count: usize) -> *mut T {
        assert!(count * size_of::<T>() <= self.len);
        (self.base + self.len - count * size_of::<T>()) as *mut T
    }

    pub(super) fn fill(&self, value: u8) {
        unsafe { std::ptr::write_bytes(self.base as *mut u8, value, self.len) };
    }

    pub(super) fn make_read_only(&self) {
        let mut before = 0;
        assert_ne!(unsafe { VirtualProtect(self.base as *const _, self.len, PAGE_READONLY, &mut before) }, 0);
    }

    pub(super) fn jump_at(&self, rva: usize, to: usize) {
        self.write(rva, &[&FAR_JUMP[..], &(to as u64).to_le_bytes()].concat());
    }

    pub(super) fn leave_at(&self, rva: usize) {
        self.jump_at(rva, &raw const coroq_test_title_left as usize);
    }

    pub(super) unsafe fn enter_at(&self, rva: usize, with: &mut Registers) {
        unsafe { coroq_test_title_enter(with, self.base + rva) };
    }
}

impl Drop for TitleImage {
    fn drop(&mut self) {
        unsafe { VirtualFree(self.base as *mut _, 0, MEM_RELEASE) };
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
#[repr(C, align(16))]
pub(super) struct Registers {
    pub(super) general: [u64; 16],
    pub(super) vector: [[u32; 4]; 16],
    pub(super) stack: [u64; 32],
}

pub(super) const RAX: usize = 0;
pub(super) const RCX: usize = 1;
pub(super) const RDX: usize = 2;
pub(super) const RBX: usize = 3;
pub(super) const RSI: usize = 6;
pub(super) const RDI: usize = 7;

unsafe extern "win64" {
    fn coroq_test_title_enter(with: *mut Registers, at: usize);
    static coroq_test_title_left: u8;
}

core::arch::global_asm!(
    r"
    .text
    .globl coroq_test_title_enter
    .globl coroq_test_title_left
coroq_test_title_enter:
    push rbx
    push rbp
    push rdi
    push rsi
    push r12
    push r13
    push r14
    push r15
    sub rsp, 0xa8
    movaps [rsp], xmm6
    movaps [rsp + 0x10], xmm7
    movaps [rsp + 0x20], xmm8
    movaps [rsp + 0x30], xmm9
    movaps [rsp + 0x40], xmm10
    movaps [rsp + 0x50], xmm11
    movaps [rsp + 0x60], xmm12
    movaps [rsp + 0x70], xmm13
    movaps [rsp + 0x80], xmm14
    movaps [rsp + 0x90], xmm15
    sub rsp, 0xc00
    or qword ptr [rsp], 0
    sub rsp, 0xc00
    mov [rsp + 0x17f0], rcx
    mov [rsp + 0x17e8], rdx
    xor eax, eax
2:
    mov rdx, [rcx + rax*8 + 0x180]
    mov [rsp + rax*8], rdx
    inc eax
    cmp eax, 32
    jne 2b
    movaps xmm0, [rcx + 0x80]
    movaps xmm1, [rcx + 0x90]
    movaps xmm2, [rcx + 0xa0]
    movaps xmm3, [rcx + 0xb0]
    movaps xmm4, [rcx + 0xc0]
    movaps xmm5, [rcx + 0xd0]
    movaps xmm6, [rcx + 0xe0]
    movaps xmm7, [rcx + 0xf0]
    movaps xmm8, [rcx + 0x100]
    movaps xmm9, [rcx + 0x110]
    movaps xmm10, [rcx + 0x120]
    movaps xmm11, [rcx + 0x130]
    movaps xmm12, [rcx + 0x140]
    movaps xmm13, [rcx + 0x150]
    movaps xmm14, [rcx + 0x160]
    movaps xmm15, [rcx + 0x170]
    mov rax, [rcx]
    mov rdx, [rcx + 0x10]
    mov rbx, [rcx + 0x18]
    mov rbp, [rcx + 0x28]
    mov rsi, [rcx + 0x30]
    mov rdi, [rcx + 0x38]
    mov r8, [rcx + 0x40]
    mov r9, [rcx + 0x48]
    mov r10, [rcx + 0x50]
    mov r11, [rcx + 0x58]
    mov r12, [rcx + 0x60]
    mov r13, [rcx + 0x68]
    mov r14, [rcx + 0x70]
    mov r15, [rcx + 0x78]
    mov rcx, [rcx + 8]
    jmp qword ptr [rsp + 0x17e8]
coroq_test_title_left:
    mov [rsp + 0x17e8], rax
    mov rax, [rsp + 0x17f0]
    mov [rax + 8], rcx
    mov [rax + 0x10], rdx
    mov [rax + 0x18], rbx
    mov [rax + 0x28], rbp
    mov [rax + 0x30], rsi
    mov [rax + 0x38], rdi
    mov [rax + 0x40], r8
    mov [rax + 0x48], r9
    mov [rax + 0x50], r10
    mov [rax + 0x58], r11
    mov [rax + 0x60], r12
    mov [rax + 0x68], r13
    mov [rax + 0x70], r14
    mov [rax + 0x78], r15
    mov rcx, [rsp + 0x17e8]
    mov [rax], rcx
    movaps [rax + 0x80], xmm0
    movaps [rax + 0x90], xmm1
    movaps [rax + 0xa0], xmm2
    movaps [rax + 0xb0], xmm3
    movaps [rax + 0xc0], xmm4
    movaps [rax + 0xd0], xmm5
    movaps [rax + 0xe0], xmm6
    movaps [rax + 0xf0], xmm7
    movaps [rax + 0x100], xmm8
    movaps [rax + 0x110], xmm9
    movaps [rax + 0x120], xmm10
    movaps [rax + 0x130], xmm11
    movaps [rax + 0x140], xmm12
    movaps [rax + 0x150], xmm13
    movaps [rax + 0x160], xmm14
    movaps [rax + 0x170], xmm15
    xor ecx, ecx
3:
    mov rdx, [rsp + rcx*8]
    mov [rax + rcx*8 + 0x180], rdx
    inc ecx
    cmp ecx, 32
    jne 3b
    vzeroupper
    add rsp, 0x1800
    movaps xmm6, [rsp]
    movaps xmm7, [rsp + 0x10]
    movaps xmm8, [rsp + 0x20]
    movaps xmm9, [rsp + 0x30]
    movaps xmm10, [rsp + 0x40]
    movaps xmm11, [rsp + 0x50]
    movaps xmm12, [rsp + 0x60]
    movaps xmm13, [rsp + 0x70]
    movaps xmm14, [rsp + 0x80]
    movaps xmm15, [rsp + 0x90]
    add rsp, 0xa8
    pop r15
    pop r14
    pop r13
    pop r12
    pop rsi
    pop rdi
    pop rbp
    pop rbx
    ret
    "
);
