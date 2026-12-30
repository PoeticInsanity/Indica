// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.ObjectModel;

namespace Coroq {
// Thin read-only adapter from the storage/model layer to the UI interfaces. It never
// copies catalog text, fabricates definitions/entries, or writes any state.
internal static class AchievementsAdapter {
    internal static IAchievementsUiCatalog ToUiCatalog(AchievementCatalog catalog) {
        if (catalog == null) return null;
        return new CatalogAdapter(catalog);
    }

    internal static IAchievementsUiSnapshot ToUiSnapshot(AchievementSnapshot snapshot) {
        if (snapshot == null) return null;
        return new SnapshotAdapter(snapshot);
    }

    internal static AchievementsUiModel BuildUiModel(AchievementCatalog catalog,AchievementSnapshot snapshot,Locale locale,DateTime nowLocal) {
        return AchievementsUiModel.Build(ToUiCatalog(catalog),ToUiSnapshot(snapshot),locale,nowLocal);
    }

    sealed class CatalogAdapter : IAchievementsUiCatalog {
        readonly AchievementCatalog catalog;
        internal CatalogAdapter(AchievementCatalog catalog) { this.catalog = catalog; }
        public int Schema { get { return catalog.Schema; } }
        public string TitleId { get { return catalog.TitleId; } }
        public IList<IAchievementsUiDefinition> Achievements {
            get {
                if (catalog.Achievements == null) return null;
                return new DefinitionListAdapter(catalog.Achievements);
            }
        }
    }

    sealed class DefinitionAdapter : IAchievementsUiDefinition {
        readonly AchievementDefinition definition;
        internal DefinitionAdapter(AchievementDefinition definition) { this.definition = definition; }
        public int Id { get { return definition.Id; } }
        public string Name { get { return definition.Name; } }
        public string Description { get { return definition.Description; } }
        public int Target { get { return definition.Target; } }
        public bool Hidden { get { return definition.Hidden; } }
        public string Category { get { return definition.Category; } }
        public string SourceRef { get { return definition.SourceRef; } }
    }

    sealed class DefinitionListAdapter : IList<IAchievementsUiDefinition> {
        readonly IList<AchievementDefinition> inner;
        internal DefinitionListAdapter(IList<AchievementDefinition> inner) { this.inner = inner; }
        public IAchievementsUiDefinition this[int index] {
            get { AchievementDefinition item = inner[index]; return item == null ? null : new DefinitionAdapter(item); }
            set { throw new NotSupportedException(); }
        }
        public int Count { get { return inner.Count; } }
        public bool IsReadOnly { get { return true; } }
        public void Add(IAchievementsUiDefinition item) { throw new NotSupportedException(); }
        public void Clear() { throw new NotSupportedException(); }
        public bool Contains(IAchievementsUiDefinition item) { return IndexOf(item) >= 0; }
        public void CopyTo(IAchievementsUiDefinition[] array,int arrayIndex) {
            if (array == null) throw new ArgumentNullException("array");
            for (int i = 0; i < Count; i++) array[arrayIndex + i] = this[i];
        }
        public IEnumerator<IAchievementsUiDefinition> GetEnumerator() {
            for (int i = 0; i < Count; i++) yield return this[i];
        }
        IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }
        public int IndexOf(IAchievementsUiDefinition item) {
            for (int i = 0; i < Count; i++) if (Same(this[i],item)) return i;
            return -1;
        }
        public void Insert(int index,IAchievementsUiDefinition item) { throw new NotSupportedException(); }
        public bool Remove(IAchievementsUiDefinition item) { throw new NotSupportedException(); }
        public void RemoveAt(int index) { throw new NotSupportedException(); }
        static bool Same(IAchievementsUiDefinition a,IAchievementsUiDefinition b) {
            if (Object.ReferenceEquals(a,b)) return true;
            if (a == null || b == null) return false;
            return a.Id == b.Id && String.Equals(a.Name,b.Name,StringComparison.Ordinal)
                && String.Equals(a.Description,b.Description,StringComparison.Ordinal) && a.Target == b.Target
                && a.Hidden == b.Hidden && String.Equals(a.Category,b.Category,StringComparison.Ordinal)
                && String.Equals(a.SourceRef,b.SourceRef,StringComparison.Ordinal);
        }
    }

    sealed class SnapshotAdapter : IAchievementsUiSnapshot {
        readonly AchievementSnapshot snapshot;
        internal SnapshotAdapter(AchievementSnapshot snapshot) { this.snapshot = snapshot; }
        public string TitleId { get { return snapshot.TitleId; } }
        public string ProfileId { get { return snapshot.ProfileId; } }
        public string Status { get { return snapshot.Status.ToString(); } }
        public string Health { get { return snapshot.Health.ToString(); } }
        public string Note { get { return snapshot.Note; } }
        public IDictionary<int,IAchievementsUiEntry> Entries {
            get {
                if (snapshot.Entries == null) return null;
                return new EntryDictionaryAdapter(snapshot.Entries);
            }
        }
    }

    sealed class EntryAdapter : IAchievementsUiEntry {
        readonly AchievementEntry entry;
        internal EntryAdapter(AchievementEntry entry) { this.entry = entry; }
        public int Percent { get { return entry.Percent; } }
        public string UnlockedAtUtc { get { return entry.UnlockedAtUtc; } }
        public string LastObservedAtUtc { get { return entry.LastObservedAtUtc; } }
        public long Revision { get { return entry.Revision; } }
    }

    sealed class EntryDictionaryAdapter : IDictionary<int,IAchievementsUiEntry> {
        readonly IDictionary<int,AchievementEntry> inner;
        internal EntryDictionaryAdapter(IDictionary<int,AchievementEntry> inner) { this.inner = inner; }
        public IAchievementsUiEntry this[int key] {
            get {
                AchievementEntry entry = inner[key];
                return entry == null ? null : new EntryAdapter(entry);
            }
            set { throw new NotSupportedException(); }
        }
        public ICollection<int> Keys {
            get { return new ReadOnlyCollection<int>(new List<int>(inner.Keys)); }
        }
        public ICollection<IAchievementsUiEntry> Values {
            get {
                var values = new List<IAchievementsUiEntry>();
                foreach (AchievementEntry entry in inner.Values) values.Add(entry == null ? null : new EntryAdapter(entry));
                return new ReadOnlyCollection<IAchievementsUiEntry>(values);
            }
        }
        public int Count { get { return inner.Count; } }
        public bool IsReadOnly { get { return true; } }
        public void Add(int key,IAchievementsUiEntry value) { throw new NotSupportedException(); }
        public void Add(KeyValuePair<int,IAchievementsUiEntry> item) { throw new NotSupportedException(); }
        public void Clear() { throw new NotSupportedException(); }
        public bool Contains(KeyValuePair<int,IAchievementsUiEntry> item) {
            AchievementEntry entry;
            if (!inner.TryGetValue(item.Key,out entry)) return false;
            return Same(entry == null ? null : new EntryAdapter(entry),item.Value);
        }
        public bool ContainsKey(int key) { return inner.ContainsKey(key); }
        public void CopyTo(KeyValuePair<int,IAchievementsUiEntry>[] array,int arrayIndex) {
            if (array == null) throw new ArgumentNullException("array");
            int at = arrayIndex;
            foreach (KeyValuePair<int,IAchievementsUiEntry> pair in this) array[at++] = pair;
        }
        public IEnumerator<KeyValuePair<int,IAchievementsUiEntry>> GetEnumerator() {
            foreach (KeyValuePair<int,AchievementEntry> pair in inner) {
                IAchievementsUiEntry value = pair.Value == null ? null : new EntryAdapter(pair.Value);
                yield return new KeyValuePair<int,IAchievementsUiEntry>(pair.Key,value);
            }
        }
        IEnumerator IEnumerable.GetEnumerator() { return GetEnumerator(); }
        public bool Remove(int key) { throw new NotSupportedException(); }
        public bool Remove(KeyValuePair<int,IAchievementsUiEntry> item) { throw new NotSupportedException(); }
        public bool TryGetValue(int key,out IAchievementsUiEntry value) {
            AchievementEntry entry;
            bool found = inner.TryGetValue(key,out entry);
            value = found && entry != null ? new EntryAdapter(entry) : null;
            return found;
        }
        static bool Same(IAchievementsUiEntry a,IAchievementsUiEntry b) {
            if (Object.ReferenceEquals(a,b)) return true;
            if (a == null || b == null) return false;
            return a.Percent == b.Percent && a.Revision == b.Revision
                && String.Equals(a.UnlockedAtUtc,b.UnlockedAtUtc,StringComparison.Ordinal)
                && String.Equals(a.LastObservedAtUtc,b.LastObservedAtUtc,StringComparison.Ordinal);
        }
    }
}
}
