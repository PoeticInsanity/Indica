// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include <windows.h>
#include <psapi.h>

typedef struct coroq_fault {
    unsigned long code;
    unsigned long long at;
    unsigned long long access;
    unsigned long long address;
} coroq_fault;

typedef HRESULT(STDMETHODCALLTYPE *coroq_create)(void *self, const void *desc, const GUID *riid, void **out);

int coroq_amd_compiler_read(DWORD code, DWORD count, ULONG_PTR access, ULONG_PTR address, const void *at,
                               const void *compiler) {
    MEMORY_BASIC_INFORMATION memory;
    int near_null = (access == 0 || access == 1) && address < 0x10000;
    int indexed_null_write = access == 1 && address == 0x2000000c;
    return code == EXCEPTION_ACCESS_VIOLATION && count >= 2 && (near_null || indexed_null_write) &&
           compiler != NULL && VirtualQuery(at, &memory, sizeof(memory)) == sizeof(memory) &&
           memory.Type == MEM_IMAGE && memory.AllocationBase == compiler;
}

static int coroq_guard_filter(const EXCEPTION_POINTERS *info, coroq_fault *fault, int strict,
                                 const void *compiler) {
    const EXCEPTION_RECORD *r = info->ExceptionRecord;
    if (strict && (r->NumberParameters < 2 ||
                   !coroq_amd_compiler_read(r->ExceptionCode, r->NumberParameters, r->ExceptionInformation[0],
                                               r->ExceptionInformation[1], r->ExceptionAddress, compiler))) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    switch (r->ExceptionCode) {
    case EXCEPTION_ACCESS_VIOLATION:
    case EXCEPTION_IN_PAGE_ERROR:
    case EXCEPTION_ILLEGAL_INSTRUCTION:
    case EXCEPTION_PRIV_INSTRUCTION:
    case EXCEPTION_INT_DIVIDE_BY_ZERO:
    case EXCEPTION_INT_OVERFLOW:
    case EXCEPTION_DATATYPE_MISALIGNMENT:
    case EXCEPTION_ARRAY_BOUNDS_EXCEEDED:
        break;
    default:
        return EXCEPTION_CONTINUE_SEARCH;
    }
    fault->code = r->ExceptionCode;
    fault->at = (unsigned long long)(ULONG_PTR)r->ExceptionAddress;
    if ((r->ExceptionCode == EXCEPTION_ACCESS_VIOLATION || r->ExceptionCode == EXCEPTION_IN_PAGE_ERROR) &&
        r->NumberParameters >= 2) {
        fault->access = r->ExceptionInformation[0];
        fault->address = r->ExceptionInformation[1];
    }
    return EXCEPTION_EXECUTE_HANDLER;
}

#define COROQ_COMPILER_SIZE (4u << 20)

static const void *volatile coroq_compiler;

static const void *coroq_largest_compiler(DWORD *size) {
    HANDLE process = GetCurrentProcess();
    HMODULE modules[1024];
    DWORD needed = 0;
    const void *best = NULL;
    *size = 0;
    if (!K32EnumProcessModules(process, modules, sizeof(modules), &needed)) {
        return GetModuleHandleW(L"amdxc64.dll");
    }
    DWORD count = needed / sizeof(HMODULE);
    if (count > ARRAYSIZE(modules)) {
        count = ARRAYSIZE(modules);
    }
    for (DWORD i = 0; i < count; i++) {
        WCHAR path[1024];
        DWORD length = GetModuleFileNameW(modules[i], path, ARRAYSIZE(path));
        if (length == 0 || length >= ARRAYSIZE(path)) {
            continue;
        }
        const WCHAR *name = path + length;
        while (name > path && name[-1] != L'\\' && name[-1] != L'/') {
            name--;
        }
        MODULEINFO info;
        if (lstrcmpiW(name, L"amdxc64.dll") == 0 &&
            K32GetModuleInformation(process, modules[i], &info, sizeof(info)) && info.SizeOfImage > *size) {
            best = info.lpBaseOfDll;
            *size = info.SizeOfImage;
        }
    }
    return best != NULL ? best : GetModuleHandleW(L"amdxc64.dll");
}

const void *coroq_amd_compiler(void) {
    const void *kept = coroq_compiler;
    if (kept != NULL) {
        return kept;
    }
    DWORD size = 0;
    const void *found = coroq_largest_compiler(&size);
    if (found != NULL && size >= COROQ_COMPILER_SIZE) {
        coroq_compiler = found;
    }
    return found;
}

HRESULT coroq_guarded_create(void *create, void *self, const void *desc, const GUID *riid, void **out,
                                coroq_fault *fault, int strict, const void *compiler) {
    HRESULT result = E_FAIL;
    if (!strict) {
        compiler = NULL;
    }
    *out = NULL;
    __try {
        result = ((coroq_create)create)(self, desc, riid, out);
    } __except (coroq_guard_filter(GetExceptionInformation(), fault, strict, compiler)) {
        *out = NULL;
        result = E_FAIL;
    }
    return result;
}

HRESULT STDMETHODCALLTYPE coroq_guard_fault_for_test(void *self, const void *desc, const GUID *riid,
                                                        void **out) {
    (void)self;
    (void)desc;
    (void)riid;
    (void)out;
    return (HRESULT)(*(volatile LONG *)(ULONG_PTR)0x10);
}

HRESULT STDMETHODCALLTYPE coroq_guard_execute_fault_for_test(void *self, const void *desc, const GUID *riid,
                                                                void **out) {
    coroq_create jump = (coroq_create)(ULONG_PTR)0x22;
    return jump(self, desc, riid, out);
}
