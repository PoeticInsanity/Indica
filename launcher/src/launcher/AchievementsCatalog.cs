// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;

namespace Coroq {
// Production catalog provider for Indica 0.4.0 offline achievements.
// Metadata is derived from the audited upstream source catalog:
//   VIctory Suspect 2.0.0 engine catalog
//   (sha256 b50c70e51ab3c7ea3fee2627194fa7ba096234820f2f2d22481ae711975ade26).
// Titles/descriptions are clean-room English summaries, not the game's own
// localized text; no missing copy is invented. Attribution/notices retain the
// audited GPL-3.0-or-later source lineage.
// The catalog contains exactly the 54 base achievements (IDs 1-54). Completion
// trophy ID 1000 is a separate derived local record in AchievementsCompletion.
internal static class AchievementsCatalogProvider {
    internal const int BaseCount = 54;
    internal const int LocalCompletionId = 1000;
    internal const int LocalCompletionTarget = 54;
    internal const string CatalogPath = "Suspect-2.0.0/engine/crates/suspect-hle/src/achievements/catalog.rs";
    internal const string CatalogSha256 = "b50c70e51ab3c7ea3fee2627194fa7ba096234820f2f2d22481ae711975ade26";
    internal const string LauncherCatalogPath = "Suspect-2.0.0/launcher/src-tauri/src/tools/achievements/catalog.rs";
    internal const string LauncherCatalogSha256 = "1b356f19e08faecb943955eb0408a582a77831e23ab2364cb8803bdc842d3bfc";
    internal const string ExpectedContentDigest = "df7792bdd95c95e4a8fbf8f108253dee632effda1e5418a2daf4c0c5196368b7";

    internal static readonly string[] CreditsSourceRefs = {
        "Achievement metadata (clean-room English titles/descriptions/targets/hidden flags) derived from VIctory Suspect 2.0.0 engine/crates/suspect-hle/src/achievements/catalog.rs (sha256 b50c70e51ab3c7ea3fee2627194fa7ba096234820f2f2d22481ae711975ade26) and launcher/src-tauri/src/tools/achievements/catalog.rs (sha256 1b356f19e08faecb943955eb0408a582a77831e23ab2364cb8803bdc842d3bfc); GPL-3.0-or-later.",
        "Upstream lineage credited by the audited sources: larp-more-better v0.8.1 (GPL-3.0-or-later) and larp-frontier (GPL-3.0-or-later); engine/NOTICE.md (sha256 df296f243c1555044cd7908543ca2e0c54af6372b4d356624a8b89df562daf10) and engine/docs/upstream/CREDITS.md (sha256 a6f559741c2d9e9fb46cca9f7677f3de576b134555bbb99322952aaa834ccdc8).",
        "Audited source notices: engine/LICENSE and root LICENSE (sha256 3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986), launcher/NOTICE.md (sha256 6747b297678e21abf341f5b35adc5a22bfc3beefe749d4cbff3ca877901b77ba) and root README.md (sha256 6d05cda1de851c9052e63df33b0051bfbefaea387cf9e56c59b1968611f38781).",
        "Catalog coverage: 54 base IDs 1-54 plus separate derived local-completion ID 1000; zero held entries. Source semantics: Suspect 2.0.0 engine achievements.rs (sha256 0746c8f79a84206d3ca573fbbc9665790be1c8034a707d545e921655d0f18f78)."
    };
    internal static readonly string[] NoticesSourceRefs = {
        "Titles and descriptions are clean-room English summaries from the audited Suspect 2.0.0 catalog, not the game's own localized achievement text; no missing copy was invented.",
        "Source lineage is GPL-3.0-or-later (VIctory Suspect 2.0.0 engine/launcher NOTICE.md, larp-more-better v0.8.1, larp-frontier); attribution references are retained in CreditsSourceRefs.",
        "Achievement IDs 1-54 are the 54-entry base catalog and progress count. ID 1000 is a separate synthetic/derived local-completion record unlocked only when all 54 entries reach 100%; it is never counted in the base 54 or base gamerscore.",
        "Targets and hidden flags are verified against the audited source tables and FNV-1a parity, not live-game verified; category is intentionally empty because the audited source does not provide a category string."
    };

    sealed class Row {
        internal readonly int Id;
        internal readonly string Name;
        internal readonly string Description;
        internal readonly int Target;
        internal readonly bool Hidden;
        internal readonly int Line;
        internal Row(int id,string name,string description,int target,bool hidden,int line) {
            Id = id; Name = name; Description = description; Target = target; Hidden = hidden; Line = line;
        }
    }

    static readonly Row[] BaseRows = {
        new Row(1, "Keys Arrival", "Complete the opening story sequence in Leonida.", 1, true, 67),
        new Row(2, "Fresh Out of Parole", "Reunite and establish a foothold on the coast.", 1, true, 68),
        new Row(3, "First Score", "Pull off your first major job together.", 1, true, 69),
        new Row(4, "Vice Lights", "Reach the Vice City chapter of the story.", 1, true, 70),
        new Row(5, "Low Tide, High Stakes", "Finish the Grassrivers story arc.", 1, true, 71),
        new Row(6, "Port Authority", "Complete the Port Gellhorn story chapter.", 1, true, 72),
        new Row(7, "Into the Hills", "Complete the Mount Kalaga story chapter.", 1, true, 73),
        new Row(8, "Neon Fallout", "Survive the mid-story turning point.", 1, true, 74),
        new Row(9, "All Bets In", "Complete the penultimate heist setup.", 1, true, 75),
        new Row(10, "Heat Wave", "Escape the state-wide crackdown.", 1, true, 76),
        new Row(11, "Point of No Return", "Lock in your plan for the final job.", 1, true, 77),
        new Row(12, "Sunset Over Vice", "Complete the main story finale.", 1, true, 78),
        new Row(13, "State Champion", "Reach 100% total game completion across Leonida.", 100, false, 80),
        new Row(14, "Daredevil Circuit", "Complete all 250 stunt challenges across the state.", 250, false, 81),
        new Row(15, "Jack of All Trades", "Try all 9 distinct recreation and side activity types.", 9, false, 82),
        new Row(16, "Deadeye Discipline", "Clear all 42 shooting range drills.", 42, false, 83),
        new Row(17, "Airspace Ace", "Win all 14 drone race courses.", 14, false, 84),
        new Row(18, "Street Legend", "Finish first in 20 sanctioned street and off-road races.", 20, false, 85),
        new Row(19, "Clean Getaway", "Lose a maximum-level police pursuit.", 1, false, 86),
        new Row(20, "Two-Lane Drift", "Hold a clean continuous drift at high speed.", 1, false, 87),
        new Row(21, "Full Throttle", "Reach top speed in a tuned performance car.", 1, false, 88),
        new Row(22, "Coastal Flyer", "Pilot an aircraft cleanly under key bridges.", 1, false, 89),
        new Row(23, "Deep Water", "Explore the reefs and wrecks off the Leonida Keys.", 1, false, 90),
        new Row(24, "Local Legends", "Complete all 8 stranger storylines across Leonida.", 8, false, 91),
        new Row(25, "Good Samaritan", "Step in to resolve a roadside world encounter.", 1, false, 92),
        new Row(26, "Night Owl", "Visit a club and take in a full late-night set.", 1, false, 93),
        new Row(27, "Inner Calm", "Discover and complete all 18 meditation spots.", 18, false, 94),
        new Row(28, "Picture Perfect", "Capture and save a scenic shot with Photo Studio.", 1, false, 95),
        new Row(29, "Full Deck", "Assemble all 3 collectible card sets.", 3, false, 96),
        new Row(30, "Checked In Everywhere", "Log in at all 100 social check-in landmarks.", 100, false, 97),
        new Row(31, "Challenge Accepted", "Complete 50 gameplay and mastery challenges.", 50, false, 98),
        new Row(32, "Custom Ride", "Fully upgrade a personal vehicle at a mod shop.", 1, false, 99),
        new Row(33, "Fresh Fit", "Assemble a custom outfit across every apparel slot.", 1, false, 100),
        new Row(34, "Motorhead", "Drive 100 unique vehicle models across Leonida.", 100, false, 101),
        new Row(35, "Open Water", "Cross the channel on a personal watercraft.", 1, false, 102),
        new Row(36, "Swamp Runner", "Navigate the wetlands at speed in an airboat.", 1, false, 103),
        new Row(37, "Backcountry Tracker", "Observe rare wildlife in the northern wilds.", 1, false, 104),
        new Row(38, "Silent Approach", "Clear an enemy compound without tripping an alarm.", 1, false, 105),
        new Row(39, "Vault Cracker", "Crack all 5 regional bank vaults.", 5, false, 106),
        new Row(40, "High Roller", "Win a big payout at a local wagering venue.", 1, false, 107),
        new Row(41, "Cartographer", "Reveal all 52 map regions across Leonida.", 52, false, 108),
        new Row(42, "Turf Cleared", "Shut down all 9 rival gang operations.", 9, false, 109),
        new Row(43, "Partner Sync", "Execute a seamless dual-character takedown.", 1, false, 110),
        new Row(44, "Bounty Hunter", "Bring in a high-value bail target alive.", 1, false, 111),
        new Row(45, "Off the Grid", "Evade search helicopters from the wilderness.", 1, true, 112),
        new Row(46, "Urban Legend", "Uncover a hidden Leonida urban myth encounter.", 1, true, 113),
        new Row(47, "Crossroads", "Reach 500 cumulative world reputation choices.", 500, false, 114),
        new Row(48, "Air Support", "Land a helicopter on a downtown skyscraper pad.", 1, false, 115),
        new Row(49, "Precision Driver", "Finish a timed point-to-point run with zero collisions.", 1, false, 116),
        new Row(50, "Arsenal Ready", "Customize a full loadout with optics and grips.", 1, false, 117),
        new Row(51, "Dirty Money", "Collect 250,000 in marked bills.", 250000, false, 118),
        new Row(52, "Big Spender", "Spend 100,000 across shops and services.", 100000, false, 119),
        new Row(53, "Real Estate Mogul", "Acquire all 8 purchasable garages.", 8, false, 120),
        new Row(54, "Scooter Duo", "Cruise 10 miles alongside your partner on scooters.", 10, false, 121),
    };

    internal static string CatalogSourceRef(int line) {
        return CatalogPath + "#L" + line.ToString(CultureInfo.InvariantCulture) + " (sha256 " + CatalogSha256 + ")";
    }

    // Returns a fresh catalog instance so callers cannot share mutable lists.
    internal static AchievementCatalog Create() {
        var catalog = new AchievementCatalog {
            Schema = AchievementsModel.SchemaVersion,
            TitleId = AchievementsModel.TitleId
        };
        foreach (string credit in CreditsSourceRefs) catalog.CreditsSourceRefs.Add(credit);
        foreach (string notice in NoticesSourceRefs) catalog.NoticesSourceRefs.Add(notice);
        foreach (Row row in BaseRows) {
            catalog.Achievements.Add(new AchievementDefinition {
                Id = row.Id,
                Name = row.Name,
                Description = row.Description,
                Target = row.Target,
                Hidden = row.Hidden,
                // Audited source provides tier/gamerscore, not a category; leave empty rather than invent one.
                Category = String.Empty,
                SourceRef = CatalogSourceRef(row.Line)
            });
        }
        return catalog;
    }
}
}
