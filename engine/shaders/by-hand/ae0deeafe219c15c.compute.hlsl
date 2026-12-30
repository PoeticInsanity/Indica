// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "flights.hlsli"

float3 Thrown(Start start, float3 way, float pull) { return Scaled(way, pull); }

Start Born(Birth birth, uint mixed, Part part, Emitter emitter, uint partShift)
{
    uint boneShift = (ud[2].z >> 22) & 12;
    uint remapShift = (ud[2].z >> 18) & 12;
#include "birthplace.hlsli"
    Start start;
    start.at = world;
    start.facing = facing;
    start.along = 0.0;
    start.inside = inside;
    return start;
}

void Bear(Birth birth, uint partNumber, Part part, Emitter emitter, uint partShift)
{
    uint mixed = Mixed(birth.number + emitter.seed);
    Fly(birth, mixed, emitter, Born(birth, mixed, part, emitter, partShift));
}
