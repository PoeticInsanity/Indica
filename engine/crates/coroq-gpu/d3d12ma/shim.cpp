// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include <atomic>

#include "D3D12MemAlloc.h"

extern "C" void coroq_d3d12ma_free_whole(D3D12MA::Allocation* piece, int stays);

static const GUID PIECE = { 0x5c2e8e1b, 0x93f4, 0x4b0c, { 0xa6, 0xd1, 0x3e, 0x7f, 0x0b, 0x2a, 0x9c, 0x44 } };

struct Heaps {
    D3D12MA::Allocator* allocator;
    D3D12MA::Pool* pools[5];
    D3D12MA::Pool* pc[2];
    UINT64 blocks[5];
    int (*bound)(UINT64 held, UINT64 live, UINT64 block);
    std::atomic<D3D12MA::Allocation*> ahead[5];
};

static const UINT64 MEDIUM_MOST = 1 << 20;
static const UINT64 LARGE_MOST = 4 << 20;

static D3D12_HEAP_FLAGS holds(int target) {
    return target ? D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES : D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES;
}

extern "C" HRESULT coroq_d3d12ma_create(ID3D12Device* device, IDXGIAdapter* adapter, const UINT64* blocks, int low,
                                          int (*bound)(UINT64, UINT64, UINT64), Heaps** heaps) {
    *heaps = nullptr;
    D3D12MA::ALLOCATOR_DESC desc = {};
    desc.pDevice = device;
    desc.pAdapter = adapter;
    desc.Flags = D3D12MA::ALLOCATOR_FLAG_DEFAULT_POOLS_NOT_ZEROED;
    if (!blocks[0] || !blocks[1] || !blocks[2]) return E_INVALIDARG;
    Heaps* made = new Heaps();
    made->allocator = nullptr;
    made->pc[0] = made->pc[1] = nullptr;
    for (int i = 0; i < 5; ++i) {
        made->pools[i] = nullptr;
        made->blocks[i] = blocks[i];
        made->ahead[i].store(nullptr);
    }
    made->bound = bound;
    HRESULT hr = D3D12MA::CreateAllocator(&desc, &made->allocator);
    for (int i = 0; SUCCEEDED(hr) && i < 5; ++i) {
        if (!blocks[i]) continue;
        D3D12MA::POOL_DESC pool = {};
        pool.HeapProperties.Type = D3D12_HEAP_TYPE_DEFAULT;
        pool.HeapFlags = holds(i == 1) | D3D12MA_RECOMMENDED_HEAP_FLAGS;
        pool.BlockSize = blocks[i];
        if ((low & 1) && i != 1) pool.ResidencyPriority = D3D12_RESIDENCY_PRIORITY_LOW;
        if ((low & 2) && i == 1)
            pool.ResidencyPriority = (low & 4) ? (D3D12_RESIDENCY_PRIORITY)0xa0020000 : D3D12_RESIDENCY_PRIORITY_HIGH;
        hr = made->allocator->CreatePool(&pool, &made->pools[i]);
    }
    if (FAILED(hr)) {
        for (D3D12MA::Pool* pool : made->pools)
            if (pool) pool->Release();
        if (made->allocator) made->allocator->Release();
        delete made;
        return hr;
    }
    *heaps = made;
    return S_OK;
}

static const UINT64 SMALL_MOST = 128 << 10;
static const UINT64 TIGHT_MOST = 256 << 10;
static const UINT32 HOW_TIGHT = 512;
static const D3D12_RESOURCE_FLAGS TIGHT = (D3D12_RESOURCE_FLAGS)0x400;

static std::atomic<int> tight_on{0};

extern "C" void coroq_d3d12ma_set_tight(int on) {
    tight_on.store(on, std::memory_order_relaxed);
}

static bool on_tight(ID3D12Device* device, D3D12_RESOURCE_DESC* desc, D3D12_RESOURCE_ALLOCATION_INFO* info, UINT64 beat) {
    if (!tight_on.load(std::memory_order_relaxed) || info->SizeInBytes > TIGHT_MOST || desc->Alignment != 0 ||
        desc->SampleDesc.Count != 1 || desc->Layout != D3D12_TEXTURE_LAYOUT_UNKNOWN ||
        desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ||
        (desc->Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL |
                        D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER | TIGHT)))
        return false;
    D3D12_RESOURCE_DESC asked = *desc;
    asked.Flags |= TIGHT;
    D3D12_RESOURCE_ALLOCATION_INFO on = device->GetResourceAllocationInfo(0, 1, &asked);
    if (on.SizeInBytes == UINT64_MAX || on.SizeInBytes == 0 || on.Alignment == 0 ||
        (on.Alignment & (on.Alignment - 1)) != 0)
        return false;
    on.SizeInBytes = (on.SizeInBytes + 3) & ~3ull;
    if (on.SizeInBytes >= beat) return false;
    *desc = asked;
    *info = on;
    return true;
}

static bool on_4k(ID3D12Device* device, D3D12_RESOURCE_DESC* desc, D3D12_RESOURCE_ALLOCATION_INFO* whole) {
    if (whole->SizeInBytes > SMALL_MOST || desc->Alignment != 0 || desc->SampleDesc.Count != 1 ||
        desc->Layout != D3D12_TEXTURE_LAYOUT_UNKNOWN || desc->Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ||
        (desc->Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)))
        return false;
    desc->Alignment = D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT;
    const D3D12_RESOURCE_ALLOCATION_INFO on = device->GetResourceAllocationInfo(0, 1, desc);
    if (on.SizeInBytes != UINT64_MAX && on.Alignment == D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT &&
        on.SizeInBytes < whole->SizeInBytes) {
        *whole = on;
        return true;
    }
    desc->Alignment = 0;
    return false;
}

static int pool_of(const Heaps* heaps, int target, bool on_small, UINT64 size) {
    if (target) return 1;
    if (on_small) return 2;
    if (heaps->pools[3] && size <= MEDIUM_MOST) return 3;
    if (heaps->pools[4] && size <= LARGE_MOST) return 4;
    return 0;
}

static UINT64 ahead_bytes(Heaps* heaps, int at) {
    return heaps->ahead[at].load() ? heaps->blocks[at] : 0;
}

static bool may_make(Heaps* heaps, int at) {
    if (!heaps->bound || at < 2) return true;
    D3D12MA::Statistics s = {};
    heaps->pools[at]->GetStatistics(&s);
    const UINT64 ahead = ahead_bytes(heaps, at);
    const UINT64 live = s.AllocationBytes > ahead ? s.AllocationBytes - ahead : 0;
    return heaps->bound(s.BlockBytes, live, heaps->blocks[at]) != 0;
}

static bool take_ahead(Heaps* heaps, int at) {
    D3D12MA::Allocation* ahead = heaps->ahead[at].exchange(nullptr);
    if (!ahead) return false;
    coroq_d3d12ma_free_whole(ahead, 1);
    return true;
}

static HRESULT on_piece(ID3D12Device* device, D3D12MA::Allocation* piece, const D3D12_RESOURCE_DESC* desc,
                        D3D12_RESOURCE_STATES state, ID3D12Resource** texture) {
    HRESULT hr = device->CreatePlacedResource(piece->GetHeap(), piece->GetOffset(), desc, state, nullptr, IID_PPV_ARGS(texture));
    if (SUCCEEDED(hr)) hr = (*texture)->SetPrivateDataInterface(PIECE, piece);
    piece->Release();
    if (FAILED(hr) && *texture) {
        (*texture)->Release();
        *texture = nullptr;
    }
    return hr;
}

static HRESULT place(Heaps* heaps, ID3D12Device* device, const D3D12_RESOURCE_DESC* desc,
                     const D3D12_RESOURCE_ALLOCATION_INFO* info, bool on_small, D3D12_RESOURCE_STATES state, BOOL grow,
                     ID3D12Resource** texture, UINT32* how, ID3D12Heap** heap) {
    *texture = nullptr;
    *how = 0;
    *heap = nullptr;
    const int target = (desc->Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)) != 0;
    D3D12MA::Allocation* piece = nullptr;
    HRESULT hr = E_OUTOFMEMORY;
    const int at = pool_of(heaps, target, on_small, info->SizeInBytes);
    bool own = info->SizeInBytes > heaps->blocks[at];
    UINT32 also = 0;
    if (!own) {
        D3D12MA::ALLOCATION_DESC in = {};
        in.CustomPool = heaps->pools[at];
        in.Flags = D3D12MA::ALLOCATION_FLAG_NEVER_ALLOCATE;
        hr = heaps->allocator->AllocateMemory(&in, info, &piece);
        if (FAILED(hr) && take_ahead(heaps, at)) {
            hr = heaps->allocator->AllocateMemory(&in, info, &piece);
            if (SUCCEEDED(hr)) also |= 32;
        }
        if (FAILED(hr) && grow != 2) {
            if (may_make(heaps, at)) {
                in.Flags = D3D12MA::ALLOCATION_FLAG_NONE;
                hr = heaps->allocator->AllocateMemory(&in, info, &piece);
                if (SUCCEEDED(hr)) also |= 16;
                if (grow == 0) *how = 1;
            } else if (on_small || grow == 3) {
                return E_OUTOFMEMORY;
            } else {
                own = true;
                *how = 8;
            }
        }
    }
    if (own) {
        if (grow >= 2) return E_OUTOFMEMORY;
        D3D12MA::ALLOCATION_DESC mine = {};
        mine.HeapType = D3D12_HEAP_TYPE_DEFAULT;
        mine.ExtraHeapFlags = holds(target);
        mine.Flags = D3D12MA::ALLOCATION_FLAG_COMMITTED;
        hr = heaps->allocator->AllocateMemory(&mine, info, &piece);
        *how = (*how & 8) | 2;
    }
    if (FAILED(hr)) return hr;
    *how |= also | ((UINT32)at << 6);
    if ((*how & 3) != 2) *heap = piece->GetHeap();
    hr = on_piece(device, piece, desc, state, texture);
    if (FAILED(hr)) *heap = nullptr;
    return hr;
}

extern "C" HRESULT coroq_d3d12ma_texture(Heaps* heaps, ID3D12Device* device, const D3D12_RESOURCE_DESC* asked,
                                           D3D12_RESOURCE_STATES state, BOOL grow, ID3D12Resource** texture,
                                           UINT64* bytes, UINT32* how, UINT64* saved, ID3D12Heap** heap) {
    *texture = nullptr;
    *how = 0;
    *saved = 0;
    D3D12_RESOURCE_DESC desc = *asked;
    const D3D12_RESOURCE_ALLOCATION_INFO whole = device->GetResourceAllocationInfo(0, 1, &desc);
    if (whole.SizeInBytes == UINT64_MAX) return E_INVALIDARG;
    D3D12_RESOURCE_ALLOCATION_INFO info = whole;
    const bool four_k = on_4k(device, &desc, &info);
    D3D12_RESOURCE_DESC tight = *asked;
    D3D12_RESOURCE_ALLOCATION_INFO fit = whole;
    if (on_tight(device, &tight, &fit, info.SizeInBytes)) {
        *bytes = fit.SizeInBytes;
        if (SUCCEEDED(place(heaps, device, &tight, &fit, true, state, grow, texture, how, heap))) {
            *how += 4;
            *how |= HOW_TIGHT;
            *saved = whole.SizeInBytes - fit.SizeInBytes;
            return S_OK;
        }
    }
    if (four_k) {
        *bytes = info.SizeInBytes;
        if (SUCCEEDED(place(heaps, device, &desc, &info, true, state, grow, texture, how, heap))) {
            *how += 4;
            *saved = whole.SizeInBytes - info.SizeInBytes;
            return S_OK;
        }
        desc.Alignment = 0;
    }
    *bytes = whole.SizeInBytes;
    return place(heaps, device, &desc, &whole, false, state, grow, texture, how, heap);
}

extern "C" HRESULT coroq_d3d12ma_pc_pools(Heaps* heaps, UINT64 block) {
    for (D3D12MA::Pool*& pool : heaps->pc) {
        D3D12MA::POOL_DESC desc = {};
        desc.HeapProperties.Type = D3D12_HEAP_TYPE_CUSTOM;
        desc.HeapProperties.CPUPageProperty = D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE;
        desc.HeapProperties.MemoryPoolPreference = D3D12_MEMORY_POOL_L0;
        desc.HeapFlags = holds(0) | D3D12MA_RECOMMENDED_HEAP_FLAGS;
        desc.BlockSize = block;
        const HRESULT hr = heaps->allocator->CreatePool(&desc, &pool);
        if (FAILED(hr)) return hr;
    }
    return S_OK;
}

static HRESULT place_in_pc(Heaps* heaps, ID3D12Device* device, int at, const D3D12_RESOURCE_DESC* desc,
                           const D3D12_RESOURCE_ALLOCATION_INFO* info, D3D12_RESOURCE_STATES state, ID3D12Resource** texture) {
    if (!heaps->pc[at]) return E_NOINTERFACE;
    D3D12MA::ALLOCATION_DESC in = {};
    in.CustomPool = heaps->pc[at];
    D3D12MA::Allocation* piece = nullptr;
    const HRESULT hr = heaps->allocator->AllocateMemory(&in, info, &piece);
    return FAILED(hr) ? hr : on_piece(device, piece, desc, state, texture);
}

extern "C" HRESULT coroq_d3d12ma_pc_texture(Heaps* heaps, ID3D12Device* device, const D3D12_RESOURCE_DESC* asked,
                                              D3D12_RESOURCE_STATES state, ID3D12Resource** texture, UINT64* bytes) {
    *texture = nullptr;
    *bytes = 0;
    if (asked->Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)) return E_INVALIDARG;
    const D3D12_RESOURCE_ALLOCATION_INFO whole = device->GetResourceAllocationInfo(0, 1, asked);
    if (whole.SizeInBytes == UINT64_MAX || whole.SizeInBytes > MEDIUM_MOST) return E_INVALIDARG;
    D3D12_RESOURCE_DESC desc = *asked;
    D3D12_RESOURCE_ALLOCATION_INFO info = whole;
    const bool four_k = on_4k(device, &desc, &info);
    D3D12_RESOURCE_DESC tight = *asked;
    D3D12_RESOURCE_ALLOCATION_INFO fit = whole;
    if (on_tight(device, &tight, &fit, info.SizeInBytes) &&
        SUCCEEDED(place_in_pc(heaps, device, 0, &tight, &fit, state, texture))) {
        *bytes = fit.SizeInBytes;
        return S_OK;
    }
    if (four_k && SUCCEEDED(place_in_pc(heaps, device, 0, &desc, &info, state, texture))) {
        *bytes = info.SizeInBytes;
        return S_OK;
    }
    *bytes = whole.SizeInBytes;
    return place_in_pc(heaps, device, 1, asked, &whole, state, texture);
}

extern "C" void coroq_d3d12ma_pc_held(Heaps* heaps, UINT64* count, UINT64* held, UINT64* textures, UINT64* taken) {
    *count = *held = *textures = *taken = 0;
    for (D3D12MA::Pool* pool : heaps->pc) {
        if (!pool) continue;
        D3D12MA::Statistics s = {};
        pool->GetStatistics(&s);
        *count += s.BlockCount;
        *held += s.BlockBytes;
        *textures += s.AllocationCount;
        *taken += s.AllocationBytes;
    }
}

extern "C" void coroq_d3d12ma_bytes(Heaps* heaps, UINT64* all, UINT64* taken) {
    D3D12MA::Budget own = {};
    heaps->allocator->GetBudget(&own, nullptr);
    UINT64 pc[4] = {};
    if (heaps->allocator->IsUMA()) coroq_d3d12ma_pc_held(heaps, &pc[0], &pc[1], &pc[2], &pc[3]);
    *all = own.Stats.BlockBytes > pc[1] ? own.Stats.BlockBytes - pc[1] : 0;
    UINT64 ahead = pc[3];
    for (int i = 0; i < 5; ++i) ahead += ahead_bytes(heaps, i);
    *taken = own.Stats.AllocationBytes > ahead ? own.Stats.AllocationBytes - ahead : 0;
}

extern "C" void coroq_d3d12ma_pool(Heaps* heaps, int at, UINT64* block, UINT64* held, UINT64* taken, int* ahead) {
    *block = *held = *taken = 0;
    *ahead = 0;
    if (at < 0 || at >= 5 || !heaps->pools[at]) return;
    D3D12MA::Statistics s = {};
    heaps->pools[at]->GetStatistics(&s);
    const UINT64 mine = ahead_bytes(heaps, at);
    *block = heaps->blocks[at];
    *held = s.BlockBytes;
    *taken = s.AllocationBytes > mine ? s.AllocationBytes - mine : 0;
    *ahead = mine != 0;
}

extern "C" int coroq_d3d12ma_room(Heaps* heaps, int at, UINT64* free) {
    *free = 0;
    if (at < 0 || at >= 5 || !heaps->pools[at]) return 0;
    D3D12MA::Statistics s = {};
    if (!heaps->pools[at]->TryGetCoroqStatistics(&s)) return -1;
    const UINT64 mine = ahead_bytes(heaps, at);
    const UINT64 taken = s.AllocationBytes > mine ? s.AllocationBytes - mine : 0;
    *free = s.BlockBytes > taken ? s.BlockBytes - taken : 0;
    return 1;
}

static HRESULT whole_block(Heaps* heaps, int at, D3D12MA::ALLOCATION_FLAGS flags, D3D12MA::Allocation** piece) {
    D3D12MA::ALLOCATION_DESC in = {};
    in.CustomPool = heaps->pools[at];
    in.Flags = flags;
    D3D12_RESOURCE_ALLOCATION_INFO whole = {};
    whole.SizeInBytes = heaps->blocks[at];
    whole.Alignment = D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT;
    return heaps->allocator->AllocateMemory(&in, &whole, piece);
}

extern "C" HRESULT coroq_d3d12ma_make_ahead(Heaps* heaps, int at, int* made) {
    *made = 0;
    if (at < 0 || at >= 5 || !heaps->pools[at]) return E_INVALIDARG;
    if (heaps->ahead[at].load()) return S_FALSE;
    if (!may_make(heaps, at)) return E_OUTOFMEMORY;
    D3D12MA::Statistics before = {};
    heaps->pools[at]->GetStatistics(&before);
    D3D12MA::Allocation* piece = nullptr;
    const HRESULT hr = whole_block(heaps, at, D3D12MA::ALLOCATION_FLAG_NONE, &piece);
    if (FAILED(hr)) return hr;
    D3D12MA::Statistics after = {};
    heaps->pools[at]->GetStatistics(&after);
    *made = after.BlockCount > before.BlockCount;
    D3D12MA::Allocation* none = nullptr;
    if (!heaps->ahead[at].compare_exchange_strong(none, piece)) {
        piece->Release();
        return S_FALSE;
    }
    return S_OK;
}

extern "C" void coroq_d3d12ma_empty_wait(Heaps* heaps, int at, int wait) {
    if (at >= 0 && at < 5 && heaps->pools[at]) heaps->pools[at]->SetCoroqEmptyBlocksWait(wait != 0);
}

extern "C" UINT32 coroq_d3d12ma_settle_empty(Heaps* heaps, int at, int keep, UINT32 most, int* kept) {
    *kept = 0;
    if (at < 0 || at >= 5 || !heaps->pools[at]) return 0;
    UINT32 gone = 0;
    D3D12MA::Allocation* piece = nullptr;
    while (gone < most && SUCCEEDED(whole_block(heaps, at, D3D12MA::ALLOCATION_FLAG_NEVER_ALLOCATE, &piece))) {
        D3D12MA::Allocation* none = nullptr;
        if (keep && !*kept && heaps->ahead[at].compare_exchange_strong(none, piece)) {
            *kept = 1;
            continue;
        }
        coroq_d3d12ma_free_whole(piece, 0);
        ++gone;
    }
    return gone;
}

extern "C" int coroq_d3d12ma_drop_ahead(Heaps* heaps, int at) {
    if (at < 0 || at >= 5) return 0;
    D3D12MA::Allocation* ahead = heaps->ahead[at].exchange(nullptr);
    if (!ahead) return 0;
    coroq_d3d12ma_free_whole(ahead, 0);
    return 1;
}

extern "C" void coroq_d3d12ma_blocks(Heaps* heaps, UINT64* count, UINT64* bytes) {
    *count = 0;
    *bytes = 0;
    for (D3D12MA::Pool* pool : heaps->pools) {
        if (!pool) continue;
        D3D12MA::Statistics s = {};
        pool->GetStatistics(&s);
        *count += s.BlockCount;
        *bytes += s.BlockBytes;
    }
}

extern "C" HRESULT coroq_d3d12ma_test_tlsf_best_fit() {
    const D3D12MA::VIRTUAL_ALLOCATION_FLAGS strategies[] = {
        D3D12MA::VIRTUAL_ALLOCATION_FLAG_NONE,
        D3D12MA::VIRTUAL_ALLOCATION_FLAG_STRATEGY_MIN_TIME,
        D3D12MA::VIRTUAL_ALLOCATION_FLAG_STRATEGY_MIN_MEMORY,
        D3D12MA::VIRTUAL_ALLOCATION_FLAG_STRATEGY_MIN_OFFSET,
    };
    for (const D3D12MA::VIRTUAL_ALLOCATION_FLAGS strategy : strategies) {
        const D3D12MA::VIRTUAL_BLOCK_DESC blockDesc = { D3D12MA::VIRTUAL_BLOCK_FLAG_NONE, 2048, nullptr };
        D3D12MA::VirtualBlock* block = nullptr;
        const HRESULT created = D3D12MA::CreateVirtualBlock(&blockDesc, &block);
        if (FAILED(created)) return created;
        const auto reserve = [block](UINT64 size, UINT64 expected, D3D12MA::VirtualAllocation& allocation) {
            const D3D12MA::VIRTUAL_ALLOCATION_DESC desc = { D3D12MA::VIRTUAL_ALLOCATION_FLAG_NONE, size, 1, nullptr };
            UINT64 offset = 0;
            return SUCCEEDED(block->Allocate(&desc, &allocation, &offset)) && offset == expected;
        };
        D3D12MA::VirtualAllocation guard = {}, fit = {}, misaligned = {};
        bool passed = reserve(16, 0, guard) && reserve(257, 16, fit) && reserve(1, 273, guard) &&
                      reserve(257, 274, misaligned) && reserve(1517, 531, guard);
        if (passed) {
            block->FreeAllocation(fit);
            block->FreeAllocation(misaligned);
            D3D12MA::VIRTUAL_ALLOCATION_DESC desc = { strategy, 257, 256, nullptr };
            D3D12MA::VirtualAllocation allocation = {};
            UINT64 offset = 0;
            passed = block->Allocate(&desc, &allocation, &offset) == E_OUTOFMEMORY;
            desc.Alignment = 16;
            passed = passed && SUCCEEDED(block->Allocate(&desc, &allocation, &offset)) && offset == 16;
        }
        block->Clear();
        block->Release();
        if (!passed) return E_FAIL;
    }
    return S_OK;
}
