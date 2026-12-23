// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

namespace Coroq {
internal static class RecycleBin {
    internal const string NoBin = "no Recycle Bin for it";
    const uint Silent = 0x4, NoQuestion = 0x10, NoFolderQuestion = 0x200, NoErrorWindow = 0x400, StopAtFirstError = 0x100000, Recycle = 0x80000, CanUndo = 0x20000000;
    const uint Recyclable = 0x80;
    const int Ok = 0, Stop = unchecked((int)0x80004004);

    [ComImport, Guid("3AD05575-8857-4850-9277-11B85BDB8E09")] class FileOperation {}

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItem {}

    [ComImport, Guid("04B0F1A7-9490-44BC-96E1-4296A31252E2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFileOperationProgressSink {
        [PreserveSig] int StartOperations();
        [PreserveSig] int FinishOperations(int result);
        [PreserveSig] int PreRenameItem(uint flags,IntPtr item,IntPtr name);
        [PreserveSig] int PostRenameItem(uint flags,IntPtr item,IntPtr name,int result,IntPtr made);
        [PreserveSig] int PreMoveItem(uint flags,IntPtr item,IntPtr folder,IntPtr name);
        [PreserveSig] int PostMoveItem(uint flags,IntPtr item,IntPtr folder,IntPtr name,int result,IntPtr made);
        [PreserveSig] int PreCopyItem(uint flags,IntPtr item,IntPtr folder,IntPtr name);
        [PreserveSig] int PostCopyItem(uint flags,IntPtr item,IntPtr folder,IntPtr name,int result,IntPtr made);
        [PreserveSig] int PreDeleteItem(uint flags,IntPtr item);
        [PreserveSig] int PostDeleteItem(uint flags,IntPtr item,int result,IntPtr made);
        [PreserveSig] int PreNewItem(uint flags,IntPtr folder,IntPtr name);
        [PreserveSig] int PostNewItem(uint flags,IntPtr folder,IntPtr name,IntPtr template,uint attributes,int result,IntPtr made);
        [PreserveSig] int UpdateProgress(uint total,uint done);
        [PreserveSig] int ResetTimer();
        [PreserveSig] int PauseTimer();
        [PreserveSig] int ResumeTimer();
    }

    [ComImport, Guid("947AAB5F-0A5C-4C13-B4D6-4BF7836FC9F8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFileOperation {
        uint Advise(IFileOperationProgressSink sink);
        void Unadvise(uint cookie);
        void SetOperationFlags(uint flags);
        void SetProgressMessage([MarshalAs(UnmanagedType.LPWStr)] string message);
        void SetProgressDialog(IntPtr dialog);
        void SetProperties(IntPtr properties);
        void SetOwnerWindow(IntPtr owner);
        void ApplyPropertiesToItem(IntPtr item);
        void ApplyPropertiesToItems(IntPtr items);
        void RenameItem(IntPtr item,[MarshalAs(UnmanagedType.LPWStr)] string name,IntPtr sink);
        void RenameItems(IntPtr items,[MarshalAs(UnmanagedType.LPWStr)] string name);
        void MoveItem(IntPtr item,IntPtr folder,[MarshalAs(UnmanagedType.LPWStr)] string name,IntPtr sink);
        void MoveItems(IntPtr items,IntPtr folder);
        void CopyItem(IntPtr item,IntPtr folder,[MarshalAs(UnmanagedType.LPWStr)] string name,IntPtr sink);
        void CopyItems(IntPtr items,IntPtr folder);
        void DeleteItem(IShellItem item,IntPtr sink);
        void DeleteItems(IntPtr items);
        void NewItem(IntPtr folder,uint attributes,[MarshalAs(UnmanagedType.LPWStr)] string name,[MarshalAs(UnmanagedType.LPWStr)] string template,IntPtr sink);
        [PreserveSig] int PerformOperations();
        [return: MarshalAs(UnmanagedType.Bool)] bool GetAnyOperationsAborted();
    }

    [DllImport("shell32.dll",CharSet = CharSet.Unicode,PreserveSig = false)]
    static extern void SHCreateItemFromParsingName(string path,IntPtr context,[MarshalAs(UnmanagedType.LPStruct)] Guid iid,out IShellItem item);

    internal sealed class Guardian : IFileOperationProgressSink {
        internal bool Refused, Taken;
        public int StartOperations() { return Ok; }
        public int FinishOperations(int result) { return Ok; }
        public int PreRenameItem(uint flags,IntPtr item,IntPtr name) { return Stop; }
        public int PostRenameItem(uint flags,IntPtr item,IntPtr name,int result,IntPtr made) { return Ok; }
        public int PreMoveItem(uint flags,IntPtr item,IntPtr folder,IntPtr name) { return Stop; }
        public int PostMoveItem(uint flags,IntPtr item,IntPtr folder,IntPtr name,int result,IntPtr made) { return Ok; }
        public int PreCopyItem(uint flags,IntPtr item,IntPtr folder,IntPtr name) { return Stop; }
        public int PostCopyItem(uint flags,IntPtr item,IntPtr folder,IntPtr name,int result,IntPtr made) { return Ok; }
        public int PreDeleteItem(uint flags,IntPtr item) {
            if ((flags & Recyclable) != 0 && !Refused) return Ok;
            Refused = true;
            return Stop;
        }
        public int PostDeleteItem(uint flags,IntPtr item,int result,IntPtr made) {
            if (result >= 0 && made != IntPtr.Zero) Taken = true;
            return Ok;
        }
        public int PreNewItem(uint flags,IntPtr folder,IntPtr name) { return Stop; }
        public int PostNewItem(uint flags,IntPtr folder,IntPtr name,IntPtr template,uint attributes,int result,IntPtr made) { return Ok; }
        public int UpdateProgress(uint total,uint done) { return Ok; }
        public int ResetTimer() { return Ok; }
        public int PauseTimer() { return Ok; }
        public int ResumeTimer() { return Ok; }
    }

    internal static string Put(string path) {
        string refused = null;
        var thread = new Thread(() => {
            try { refused = Send(path); }
            catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                refused = e.GetType().Name + " 0x" + e.HResult.ToString("X8");
            }
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.IsBackground = true;
        thread.Start();
        thread.Join();
        return refused;
    }
    static string Send(string path) {
        var guardian = new Guardian();
        var operation = (IFileOperation)new FileOperation();
        try {
            IShellItem item;
            SHCreateItemFromParsingName(path,IntPtr.Zero,typeof(IShellItem).GUID,out item);
            operation.SetOperationFlags(Silent | NoQuestion | NoFolderQuestion | NoErrorWindow | StopAtFirstError | Recycle | CanUndo);
            uint cookie = operation.Advise(guardian);
            int result;
            bool aborted;
            try {
                operation.DeleteItem(item,IntPtr.Zero);
                result = operation.PerformOperations();
                aborted = operation.GetAnyOperationsAborted();
            } finally { operation.Unadvise(cookie); }
            if (guardian.Refused) return NoBin;
            if (result < 0 || aborted) return "0x" + result.ToString("X8") + (aborted ? " stopped" : "");
            if (Directory.Exists(path) || File.Exists(path)) return "still there";
            return guardian.Taken ? null : "not in the Recycle Bin";
        } finally { Marshal.FinalReleaseComObject(operation); }
    }
}
}
