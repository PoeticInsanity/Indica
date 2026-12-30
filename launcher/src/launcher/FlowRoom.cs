// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal static class FlowRoom {
    const long LargeCard = 19968, StreamMost = 8192, StreamMostOnALargeCard = 12288;
    const double Base = 200, Rate = 50;

    internal struct Count {
        internal long Starts, With, Room;
        internal bool Enough { get { return With <= Room; } }
    }

    internal static bool Enough(VramFit.Card card,VramFit.Choice choice,long budget) { return Of(card,choice,budget).Enough; }

    internal static Count Of(VramFit.Card card,VramFit.Choice choice,long budget) {
        card.ObservedBudget = budget >> 20;
        card.Last = null;
        if (card.Console != "series-s" && (card.StreamMib == 0 || card.StreamMib >= VramFit.Calibrated.StreamX))
            card.StreamMib = card.Vram >> 20 < LargeCard ? StreamMost : StreamMostOnALargeCard;
        var fit = VramFit.Measure(card,choice);
        double drawn = (double)card.RenderWidth * card.RenderHeight / 1e6;
        return new Count { Starts = fit.Estimate, With = fit.Estimate + (long)(Base + Rate * drawn),
            Room = fit.Budget - Math.Max(fit.Budget / 16,fit.Budget < 7680 ? 512 : 256) };
    }
}
}
