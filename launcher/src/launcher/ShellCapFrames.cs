// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    TextBlock RateSeriesNote(GraphicsSettings g,bool displayed) {
        string series = CapFrames.Series(locale.Code,M("menu.cap_frames.series"),g.MenuFrameRate,g.FrameGeneration,displayed);
        if (series == null) return null;
        var note = Text(series,13,P("Muted")); note.Margin = new Thickness(0,6,0,0); note.TextWrapping = TextWrapping.Wrap;
        return note;
    }
}
}
