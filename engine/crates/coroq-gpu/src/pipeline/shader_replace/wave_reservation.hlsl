// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Pass : register(b0, space0)
{
    uint voters;
    uint capacity;
};
ByteAddressBuffer lanes : register(t0, space0);
RWByteAddressBuffer counts : register(u0, space0);
RWByteAddressBuffer list : register(u1, space0);
RWByteAddressBuffer blocks : register(u2, space0);

[numthreads(64, 1, 1)]
void main(uint3 thread : SV_DispatchThreadID)
{
    uint lane = WaveGetLaneIndex();
    uint below = (lane >= 32u) ? 4294967295u : ((1u << (lane & 31u)) - 1u);
    if (((voters >> (lane & 31u)) & 1u) != 0u)
    {
        uint bits = lanes.Load(thread.x * 4u);
        bool _22317 = (bits & 1u) != 0u;
        bool _22319 = (bits & 2u) != 0u;
        bool _22436 = (bits & 4u) != 0u;
        bool _15594 = (bits & 8u) != 0u;
        bool _22333 = (bits & 16u) != 0u;
        bool _22423 = (bits & 32u) != 0u;
        bool _22437 = !_22436;
        uint _22585;
        if (_22317 ? (_22319 || _22437) : _22437)
        {
            _22585 = 4294967295u;
        }
        else
        {
            bool _22448 = _22317 ? (_22319 ? false : _22436) : _22436;
            uint _22450 = WaveActiveBallot(_22448).x;
            bool _22453 = !(firstbitlow(_22450) == countbits(below));
            uint _22469;
            if (_22317 ? (_22319 || _22453) : _22453)
            {
                _22469 = 0u;
            }
            else
            {
                uint _24222;
                if (_22317 && _22319)
                {
                    _24222 = 0u;
                }
                else
                {
                    counts.InterlockedAdd(0u, countbits(_22450), _24222);
                }
                _22469 = _24222;
            }
            uint _22482 = WaveReadLaneAt(_22469, firstbitlow(_22450)) + countbits(_22450 & below);
            bool _22483 = capacity > _22482;
            bool _22484 = !_22483;
            uint _24220;
            if (_22317 ? (_22319 || _22484) : _22484)
            {
                _24220 = 4294967295u;
            }
            else
            {
                uint _22498;
                counts.InterlockedMax(4u, _22482, _22498);
                bool _22500 = _22333 ? (!_22423) : true;
                if (!(_15594 ? (_22317 ? (_22319 || _22500) : _22500) : true))
                {
                    bool _22513 = _22333 && (_22423 && (_22436 && _22483));
                    bool _22516 = _15594 && (_22317 ? (_22319 ? false : _22513) : _22513);
                    uint _22518 = WaveActiveBallot(_22516).x;
                    bool _22521 = !(firstbitlow(_22518) == countbits(below));
                    uint _22535;
                    uint _22536;
                    if (_22317 ? (_22319 || _22521) : _22521)
                    {
                        _22535 = 0u;
#ifdef VOTE_IN_ARMS
                        _22536 = WaveActiveBallot(_22516).x;
#endif
                    }
                    else
                    {
                        counts.InterlockedAdd(16u, countbits(_22518), _22535);
#ifdef VOTE_IN_ARMS
                        _22536 = WaveActiveBallot(_22516).x;
#endif
                    }
#ifndef VOTE_IN_ARMS
                    _22536 = _22518;
#endif
                    uint _22571 = min(((WaveReadLaneFirst(_22535) + countbits(_22536 & below)) * 12u), 2147483584u) >> 2u;
                    list.Store(_22571 * 4u, thread.x);
                    list.Store((_22571 + 1u) * 4u, 1u);
                    list.Store((_22571 + 2u) * 4u, 0u);
                }
                _24220 = _22482;
            }
            _22585 = _24220;
        }
        blocks.Store(thread.x * 4u, _22585);
    }
}
