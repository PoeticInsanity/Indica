struct TileMoments
{
    uint2 lo;
    uint2 hi;
    float sum;
    float squares;
};

groupshared TileMoments tileParts[16];
groupshared uint tileVotes[16];
groupshared float tileDepths[16];
groupshared uint tileFirstWord;

uint tilePartCount()
{
    return (64u + WaveGetLaneCount() - 1u) / WaveGetLaneCount();
}

uint tileFirst(uint lane, uint word)
{
    if (lane == 0u)
        tileFirstWord = word;
    GroupMemoryBarrierWithGroupSync();
    return tileFirstWord;
}

uint tileOr(uint lane, uint word)
{
    uint voted = WaveActiveBitOr(word);
    if (WaveIsFirstLane())
        tileVotes[lane / WaveGetLaneCount()] = voted;
    GroupMemoryBarrierWithGroupSync();
    uint mask = tileVotes[0];
    for (uint i = 1u; i < tilePartCount(); ++i)
        mask |= tileVotes[i];
    return mask;
}

bool tileAny(uint lane, bool predicate)
{
    return tileOr(lane, uint(predicate)) != 0u;
}

float tileMin(uint lane, float depth)
{
    float nearest = WaveActiveMin(depth);
    if (WaveIsFirstLane())
        tileDepths[lane / WaveGetLaneCount()] = nearest;
    GroupMemoryBarrierWithGroupSync();
    float result = tileDepths[0];
    for (uint i = 1u; i < tilePartCount(); ++i)
        result = min(result, tileDepths[i]);
    return result;
}

TileMoments tileMoments(uint lane, uint2 codes, float visibility, float square)
{
    TileMoments part;
    part.lo = WaveActiveMin(codes);
    part.hi = WaveActiveMax(codes);
    part.sum = WaveActiveSum(visibility);
    part.squares = WaveActiveSum(square);
    if (WaveIsFirstLane())
        tileParts[lane / WaveGetLaneCount()] = part;
    GroupMemoryBarrierWithGroupSync();
    TileMoments result = tileParts[0];
    for (uint i = 1u; i < tilePartCount(); ++i)
    {
        result.lo = min(result.lo, tileParts[i].lo);
        result.hi = max(result.hi, tileParts[i].hi);
        result.sum += tileParts[i].sum;
        result.squares += tileParts[i].squares;
    }
    return result;
}
