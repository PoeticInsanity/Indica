// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Diagnostics;
using System.Globalization;

namespace Coroq {
internal static class ThreadPace {
    internal struct Trial {
        internal double Best, Whole;
        internal bool Known { get { return Best > 0; } }
    }
    const int Turns = 9, Rounds = 6, Bytes = 1 << 20, Slots = 1 << 18;
    internal static Func<Trial> Probe;
    static volatile int kept;

    static double Turn(int[] next,byte[] text,int[] table) {
        long began = Stopwatch.GetTimestamp();
        int at = 0, found = 0;
        for (int round = 0; round < Rounds; round++) {
            uint word = 2166136261;
            for (int i = 0; i < text.Length; i++) {
                byte c = text[i];
                if (c < 40) {
                    int slot = (int)(word >> 14);
                    if (table[slot] == (int)word) found++; else table[slot] = (int)word;
                    word = 2166136261;
                    at = next[(at ^ slot) & (next.Length - 1)];
                }
                else if ((c & 3) == 0) word = (word ^ c) * 16777619;
                else word = (word << 5) + word + c;
            }
        }
        kept = found + at;
        return (Stopwatch.GetTimestamp() - began) * 1000.0 / Stopwatch.Frequency;
    }
    internal static Trial Measure() {
        var pick = new Random(1);
        var next = new int[Slots]; var table = new int[Slots]; var text = new byte[Bytes];
        for (int i = 0; i < next.Length; i++) next[i] = pick.Next(next.Length);
        pick.NextBytes(text);
        var trial = new Trial { Best = Double.MaxValue, Whole = Turn(next,text,table) };
        for (int i = 0; i < Turns; i++) {
            double took = Turn(next,text,table);
            trial.Best = Math.Min(trial.Best,took); trial.Whole += took;
        }
        return trial;
    }
    static string Fixed(double value,string shape) { return value.ToString(shape,CultureInfo.InvariantCulture); }
    static string Best(Trial trial) { return trial.Known ? Fixed(trial.Best,"0.00") + " ms" : "not made"; }
    internal static string Began(Trial trial,int threads) {
        return "Thread pace: trial " + Best(trial) + " (the best of " + Turns + ", " + Fixed(trial.Whole,"0") + " ms in all), " + threads + " threads";
    }
    internal static string Ended(bool complete,int made,double threadSeconds,Trial trial) {
        return "Thread pace: " + (complete ? "the rest" : "Essential") + ", " + made + " shaders in " + Fixed(threadSeconds,"0") + " s of threads, "
            + Fixed(made / threadSeconds,"0.000") + " a second for each thread; trial " + Best(trial);
    }
}
}
