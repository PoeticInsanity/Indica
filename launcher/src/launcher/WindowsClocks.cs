// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;

namespace Coroq {
internal sealed class WindowsClocks : GpuClocks {
    internal delegate bool Ask(uint adapter,int kind,byte[] state);
    internal const string Env = "COROQ_GPU_LOAD_WINDOWS";
    internal const int EngineState = 61, CardState = 62;
    const int DeviceIds = 31, VendorAt = 4, DeviceAt = 8, ClockAt = 8, Most = 16;
    readonly Ask ask;
    readonly Action<uint> close;
    readonly object gate = new object();
    uint adapter;
    internal WindowsClocks(uint adapter,Ask ask,Action<uint> close) { this.adapter = adapter; this.ask = ask; this.close = close; }

    internal static WindowsClocks Open(Gpu gpu) {
        if (gpu == null || !gpu.device.HasValue || !Product.Enabled(Env)) return null;
        try {
            WindowsClocks found = null;
            foreach (uint card in Adapters()) {
                var ids = new byte[28];
                if (found == null && Query(card,DeviceIds,ids) && BitConverter.ToInt32(ids,VendorAt) == gpu.vendor && BitConverter.ToInt32(ids,DeviceAt) == gpu.device.Value)
                    found = new WindowsClocks(card,Query,Close);
                else Close(card);
            }
            return found;
        } catch (Exception e) {
            if (!(e is DllNotFoundException || e is EntryPointNotFoundException)) throw;
            return null;
        }
    }
    static uint[] Adapters() {
        var all = new AdapterInfo[Most];
        var held = GCHandle.Alloc(all,GCHandleType.Pinned);
        try {
            var list = new EnumInfo { Count = Most, Adapters = held.AddrOfPinnedObject() };
            if (D3DKMTEnumAdapters2(ref list) < 0) return new uint[0];
            var cards = new uint[Math.Min(Most,(int)list.Count)];
            for (int i = 0; i < cards.Length; i++) cards[i] = all[i].Adapter;
            return cards;
        } finally { held.Free(); }
    }
    static bool Query(uint adapter,int kind,byte[] state) {
        var held = GCHandle.Alloc(state,GCHandleType.Pinned);
        try {
            var query = new QueryInfo { Adapter = adapter, Type = kind, Data = held.AddrOfPinnedObject(), Size = (uint)state.Length };
            return D3DKMTQueryAdapterInfo(ref query) >= 0;
        } finally { held.Free(); }
    }
    static void Close(uint adapter) { var info = new CloseInfo { Adapter = adapter }; D3DKMTCloseAdapter(ref info); }

    internal override bool Read(out int core,out int memory) {
        core = memory = 0;
        lock (gate) {
            if (adapter == 0) return false;
            core = Clock(EngineState,56); memory = Clock(CardState,64);
        }
        return core > 0 || memory > 0;
    }
    int Clock(int kind,int size) {
        var state = new byte[size];
        return ask(adapter,kind,state) ? BenchEnvironment.Mhz(Math.Round(BitConverter.ToUInt64(state,ClockAt) / 1e6)) ?? 0 : 0;
    }
    public override void Dispose() {
        lock (gate) {
            if (adapter == 0) return;
            close(adapter); adapter = 0;
        }
    }

    [StructLayout(LayoutKind.Sequential)] struct AdapterInfo { public uint Adapter, LuidLow; public int LuidHigh; public uint Sources; public int Precise; }
    [StructLayout(LayoutKind.Sequential)] struct EnumInfo { public uint Count; public IntPtr Adapters; }
    [StructLayout(LayoutKind.Sequential)] struct QueryInfo { public uint Adapter; public int Type; public IntPtr Data; public uint Size; }
    [StructLayout(LayoutKind.Sequential)] struct CloseInfo { public uint Adapter; }
    [DllImport("gdi32.dll")] static extern int D3DKMTEnumAdapters2(ref EnumInfo list);
    [DllImport("gdi32.dll")] static extern int D3DKMTQueryAdapterInfo(ref QueryInfo query);
    [DllImport("gdi32.dll")] static extern int D3DKMTCloseAdapter(ref CloseInfo close);
}
}
