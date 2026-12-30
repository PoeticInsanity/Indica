// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal static class ThenPlayChecks {
    internal static void Run() {
        var table = new[]{
            Tuple.Create(true,true,false,true),
            Tuple.Create(true,false,false,false),
            Tuple.Create(true,true,true,false),
            Tuple.Create(true,false,true,false),
            Tuple.Create(false,true,false,false) };
        foreach (var row in table)
            if (Shell.PlayAfterWarm(row.Item1,row.Item2,row.Item3) != row.Item4)
                throw new InvalidOperationException("thenPlay: asked " + row.Item1 + ", ready " + row.Item2 + ", failed " + row.Item3);
        Console.WriteLine("thenPlay: " + table.Length + " cases");
    }
}

internal static class AfterSessionChecks {
    internal static void Run() {
        var cases = new[]{
            Tuple.Create(EngineState.Live,false,TimeSpan.FromSeconds(10),AfterSession.Step.Wait,"a live engine: wait"),
            Tuple.Create(EngineState.None,false,TimeSpan.FromMinutes(3),AfterSession.Step.Run,"no engine any more: run"),
            Tuple.Create(EngineState.Ending,false,TimeSpan.FromMinutes(3),AfterSession.Step.Run,"an ending engine: run (the preparation waits for it)"),
            Tuple.Create(EngineState.Live,true,TimeSpan.FromMinutes(3),AfterSession.Step.Played,"a game started meanwhile"),
            Tuple.Create(EngineState.None,true,TimeSpan.FromMinutes(3),AfterSession.Step.Played,"a game started, its engine gone"),
            Tuple.Create(EngineState.Live,false,TimeSpan.FromHours(12),AfterSession.Step.GiveUp,"12 h of a live engine: given up") };
        foreach (var c in cases)
            if (AfterSession.Next(c.Item1,c.Item2,c.Item3) != c.Item4)
                throw new InvalidOperationException("afterSession: " + c.Item5 + ": " + AfterSession.Next(c.Item1,c.Item2,c.Item3));
        Console.WriteLine("afterSession: " + cases.Length + " cases");
    }
}
}
