// args: <glslots.tsv> <gl_protos.txt> <function list> <outdir> [<callees to commit> [<sigs> [<COM fns> [<types.tsv> [<nan outdir>]]]]] : the module-4 re-decompile (hand-written, 2026-11-23).
// 1. every GL slot of the exe's entry-point table gets a pointer-to-function type with the GL 1.1 prototype (__stdcall),
//    so calls through the slots keep all their arguments (the default decompile drops the ones it cannot see used);
// 2. _chkstk 0x450e20 gets the alloca_probe call fixup (0x4124b0's 0x232e0-byte frame);
// 3. CRT helpers with x87 register arguments get custom storage: 0x451530 acos(double ST0) -> double ST0,
//    0x44fd40 __ftol(double ST0) -> longlong EDX:EAX.
// Then each listed function is decompiled to <outdir>/<entry>.c. Run with -readOnly: nothing is saved.
import ghidra.app.script.GhidraScript; import ghidra.app.decompiler.*; import ghidra.program.model.listing.*;
import ghidra.program.model.data.*; import ghidra.program.model.symbol.SourceType; import ghidra.program.model.util.*;
import java.io.*; import java.nio.file.*; import java.util.*;
public class RenderDecomp extends GhidraScript {
  // a line at most every 20 s, so the build's watchdog on a quiet log sees a slow PC working (review 2026-12-23)
  long beat = 0;
  void at(String f) { long n = System.currentTimeMillis(); if (n - beat > 20000) { beat = n; println("at " + f); } }
  DataType ty(String t) {
    switch (t) { case "void": return VoidDataType.dataType; case "uint": return UnsignedIntegerDataType.dataType;
      case "int": return IntegerDataType.dataType; case "float": return FloatDataType.dataType;
      case "double": return DoubleDataType.dataType; case "byte": return ByteDataType.dataType;
      default: return new PointerDataType(VoidDataType.dataType); }
  }
  // another edition's exe (tools/edition.py): its CRT helpers sit elsewhere; RENOWHERE_CRT_MAP = "us=ed,..." (hex), unset = US
  long ed(long us) {
    String m = System.getenv("RENOWHERE_CRT_MAP"); if (m == null) return us;
    for (String kv : m.split(",")) { String[] f = kv.split("="); if (Long.parseLong(f[0], 16) == us) return Long.parseLong(f[1], 16); }
    throw new RuntimeException("RENOWHERE_CRT_MAP has no entry for " + Long.toHexString(us));
  }
  public void run() throws Exception {
    String[] a = getScriptArgs();
    Map<String, String[]> protos = new HashMap<>();
    for (String l : Files.readAllLines(Paths.get(a[1]))) { l = l.trim(); if (l.isEmpty() || l.startsWith("#")) continue;
      String[] f = l.split("\\s+"); protos.put(f[0], f); }
    int typed = 0;
    for (String l : Files.readAllLines(Paths.get(a[0]))) {
      String[] f = l.split("\t"); if (f.length < 2 || f[0].equals("slot")) continue;
      String[] p = protos.get(f[1]); if (p == null) continue;
      FunctionDefinitionDataType fd = new FunctionDefinitionDataType(f[1]);
      fd.setReturnType(ty(p[1]));
      ParameterDefinition[] ps = new ParameterDefinition[p.length - 2];
      for (int i = 2; i < p.length; i++) ps[i - 2] = new ParameterDefinitionImpl("p" + (i - 2), ty(p[i]), null);
      fd.setArguments(ps); fd.setCallingConvention("__stdcall");
      var addr = toAddr(Long.parseLong(f[0], 16));
      DataUtilities.createData(currentProgram, addr, new PointerDataType(fd), 4, DataUtilities.ClearDataMode.CLEAR_ALL_CONFLICT_DATA);
      typed++;
    }
    println("GL slots typed: " + typed);
    getFunctionAt(toAddr(ed(0x450e20L))).setCallFixup("alloca_probe");
    var st0 = currentProgram.getRegister("ST0");
    Function acos = getFunctionAt(toAddr(ed(0x451530L))); acos.setCustomVariableStorage(true);
    acos.setReturn(DoubleDataType.dataType, new VariableStorage(currentProgram, st0), SourceType.USER_DEFINED);
    acos.replaceParameters(Function.FunctionUpdateType.CUSTOM_STORAGE, true, SourceType.USER_DEFINED,
        new ParameterImpl("x", DoubleDataType.dataType, new VariableStorage(currentProgram, st0), currentProgram));
    Function ftol = getFunctionAt(toAddr(ed(0x44fd40L))); ftol.setCustomVariableStorage(true);
    ftol.setReturn(LongLongDataType.dataType, new VariableStorage(currentProgram, currentProgram.getRegister("EDX"), currentProgram.getRegister("EAX")), SourceType.USER_DEFINED);
    ftol.replaceParameters(Function.FunctionUpdateType.CUSTOM_STORAGE, true, SourceType.USER_DEFINED,
        new ParameterImpl("x", DoubleDataType.dataType, new VariableStorage(currentProgram, st0), currentProgram));
    // 0x451310 = CRT pow front end: base in ST1, exponent in ST0, result in ST0 (module 4 texture sizes 2^n, 0x422a40)
    Function pw = getFunctionAt(toAddr(ed(0x451310L))); pw.setCustomVariableStorage(true);
    pw.setReturn(DoubleDataType.dataType, new VariableStorage(currentProgram, st0), SourceType.USER_DEFINED);
    pw.replaceParameters(Function.FunctionUpdateType.CUSTOM_STORAGE, true, SourceType.USER_DEFINED,
        new ParameterImpl("base", DoubleDataType.dataType, new VariableStorage(currentProgram, currentProgram.getRegister("ST1")), currentProgram),
        new ParameterImpl("e", DoubleDataType.dataType, new VariableStorage(currentProgram, st0), currentProgram));
    // optional 6th argument: forced signatures, lines "<entry hex> <type> <type> ..." (types as in gl_protos.txt): the GL
    // prototypes can propagate float types onto a caller's parameters that the code uses as ints (0x420d10, 2026-11-23)
    if (a.length > 5) for (String l : Files.readAllLines(Paths.get(a[5]))) { l = l.trim(); if (l.isEmpty() || l.startsWith("#")) continue;
      String[] f = l.split("\\s+"); Function fn = getFunctionAt(toAddr(Long.parseLong(f[0], 16)));
      // a trailing "..." = C varargs (2026-11-24: the loader's sprintf / fprintf / _open, so callers keep every argument)
      boolean va = f[f.length - 1].equals("..."); int np = f.length - 1 - (va ? 1 : 0);
      ParameterImpl[] ps = new ParameterImpl[np];
      for (int i = 1; i <= np; i++) ps[i - 1] = new ParameterImpl("param_" + i, ty(f[i]), currentProgram);
      fn.replaceParameters(Function.FunctionUpdateType.DYNAMIC_STORAGE_ALL_PARAMS, true, SourceType.USER_DEFINED, ps);
      fn.setVarArgs(va);
      // (2026-11-24) a forced signature is cdecl: 0x408f70 came out __fastcall with a phantom ECX parameter
      try { fn.setCallingConvention("__cdecl"); } catch (Exception e) { println("cc " + f[0] + ": " + e); }
      fn.setSignatureSource(SourceType.USER_DEFINED); }
    DecompInterface d = new DecompInterface(); d.openProgram(currentProgram);
    final int limit = Integer.parseInt(System.getenv().getOrDefault("RENOWHERE_DECOMPILE_SECONDS", "120"));
    new File(a[3]).mkdirs();
    // pass 1: commit each listed function's recovered parameters, so callers decompiled in pass 2 pass all their
    // arguments (0x420d10 called 0x420b20 without its three pushed arguments while its signature was unknown)
    // only for the callees listed in the optional 5th argument (a committed signature can also retype parameters:
    // a blanket commit turned 0x420d10's int parameters into floats, 2026-11-23)
    java.util.List<String> commit = a.length > 4 ? Files.readAllLines(Paths.get(a[4])) : java.util.List.of();
    for (String l : commit) { l = l.trim(); if (l.isEmpty()) continue;
      Function f = getFunctionAt(toAddr(Long.parseLong(l, 16)));
      if (f.hasCustomVariableStorage()) continue;
      at(l); DecompileResults r1 = d.decompileFunction(f, limit, monitor);
      incomplete(l, r1);
      if (r1.decompileCompleted() && r1.getHighFunction() != null)
        ghidra.program.model.pcode.HighFunctionDBUtil.commitParamsToDatabase(r1.getHighFunction(), true,
            ghidra.program.model.pcode.HighFunctionDBUtil.ReturnCommitOption.COMMIT, SourceType.ANALYSIS); }
    // optional 7th argument (2026-11-24, module 5): functions whose register-indirect calls are COM methods (comOverrides)
    java.util.Set<String> comFns = new java.util.HashSet<>();
    if (a.length > 6) for (String c : Files.readAllLines(Paths.get(a[6]))) { c = c.trim(); if (!c.isEmpty() && !c.startsWith("#")) comFns.add(c); }
    // optional <types.tsv>: the decompiler's type of every global each listed function uses, in this script's state
    // (the GL slot types and forced signatures applied), as GlobalTypes.java writes it (option C, 2026-11-30)
    PrintWriter types = a.length > 7 ? new PrintWriter(new FileWriter(a[7])) : null;
    // optional <nan outdir>: each listed function decompiled again with the NaN terms kept, in this script's state
    // (tools/c2rs.py reads them for the x87 compare rule, review 2026-11-30 D2)
    DecompInterface dn = null;
    if (a.length > 8) { new File(a[8]).mkdirs(); DecompileOptions on = new DecompileOptions();   // as d (no program options), NaN terms kept
     
      on.setNanIgnore(DecompileOptions.NanIgnoreEnum.None); dn = new DecompInterface(); dn.setOptions(on); dn.openProgram(currentProgram); }
    for (String l : Files.readAllLines(Paths.get(a[2]))) { l = l.trim(); if (l.isEmpty()) continue;
      // a listed address Ghidra has no function for (2026-11-24: the loader callback 0x425d30, only referenced as data)
      Function fl = getFunctionAt(toAddr(Long.parseLong(l, 16)));
      if (fl == null) { disassemble(toAddr(Long.parseLong(l, 16))); fl = createFunction(toAddr(Long.parseLong(l, 16)), null); }
      if (comFns.contains(l)) comOverrides(fl);
      at(l); DecompileResults r = d.decompileFunction(fl, limit, monitor);
      incomplete(l, r);
      try (PrintWriter w = new PrintWriter(new FileWriter(new File(a[3], l + ".c")))) {
        w.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// failed: " + r.getErrorMessage()); }
      if (types != null && r.getHighFunction() != null) globalTypes(types, l, r.getHighFunction());
      if (dn != null) { at(l); DecompileResults rn = dn.decompileFunction(fl, limit, monitor);
        incomplete(l, rn);
        try (PrintWriter w = new PrintWriter(new FileWriter(new File(a[8], l + ".c")))) {
          w.println(rn.decompileCompleted() ? rn.getDecompiledFunction().getC() : "// failed: " + rn.getErrorMessage()); } } }
    if (dn != null) dn.dispose();
    if (types != null) types.close();
    println("RenderDecomp done");
  }
  void incomplete(String fn, DecompileResults r) {
    if (!r.decompileCompleted()) println("INCOMPLETE " + fn + (r.isTimedOut() ? " time limit" : " error")); }
  void globalTypes(PrintWriter w, String fn, ghidra.program.model.pcode.HighFunction hf) {
    for (var it = hf.getGlobalSymbolMap().getSymbols(); it.hasNext();) { ghidra.program.model.pcode.HighSymbol s = it.next();
      DataType t = s.getDataType();
      String sg = (t instanceof AbstractIntegerDataType ai) ? (ai.isSigned() ? "1" : "0") : "-";
      String ad = s.getStorage() != null && s.getStorage().getMinAddress() != null ? s.getStorage().getMinAddress().toString() : "-";
      w.println(fn + "\t" + s.getName() + "\t" + ad + "\t" + t.getName() + "\t" + sg); }
  }
  // COM method calls (`CALL dword ptr [reg + disp]`): a call-site prototype override, __stdcall (the callee pops its
  // arguments) with as many int arguments as PUSHes precede the call since the previous CALL, capped by the method's
  // argument count by vtable offset (the count includes the prologue's register saves before a function's first call).
  // Without it Ghidra guesses the stack purge, the depth after the call is wrong and every later stack slot is misread
  // (MSVC's reuse of argument slots as GetCurrentPosition / CreateSoundBuffer outputs showed as unaffected-register names).
  // Calibrated 2026-11-24 on 0x4019a0 and 0x401000 against their hand rebuilds (scripts/ArgShadowDecomp.java experiment).
  void comOverrides(Function fn) throws Exception {
    java.util.Map<Integer, Integer> arity = java.util.Map.ofEntries(java.util.Map.entry(0x8, 1), java.util.Map.entry(0xc, 4),
        java.util.Map.entry(0x10, 3), java.util.Map.entry(0x14, 4), java.util.Map.entry(0x18, 3), java.util.Map.entry(0x24, 2),
        java.util.Map.entry(0x2c, 8), java.util.Map.entry(0x30, 4), java.util.Map.entry(0x34, 2), java.util.Map.entry(0x38, 2),
        java.util.Map.entry(0x3c, 2), java.util.Map.entry(0x40, 2), java.util.Map.entry(0x44, 2), java.util.Map.entry(0x48, 1),
        java.util.Map.entry(0x4c, 5), java.util.Map.entry(0x50, 1));
    int pushes = 0;
    for (Instruction ins : currentProgram.getListing().getInstructions(fn.getBody(), true)) {
      String s = ins.toString();
      if (s.startsWith("PUSH ")) { pushes++; continue; }
      if (!s.startsWith("CALL ")) continue;
      java.util.regex.Matcher m = java.util.regex.Pattern.compile("^CALL dword ptr \\[E\\w\\w(?: \\+ (0x[0-9a-f]+))?\\]$").matcher(s);
      if (m.matches()) {
        int vo = m.group(1) != null ? Integer.parseInt(m.group(1).substring(2), 16) : 0;
        int n = arity.containsKey(vo) ? Math.min(pushes, arity.get(vo)) : pushes;
        ghidra.program.model.data.FunctionDefinitionDataType sig = new ghidra.program.model.data.FunctionDefinitionDataType("com_" + n);
        ghidra.program.model.data.ParameterDefinition[] pd = new ghidra.program.model.data.ParameterDefinition[n];
        for (int k = 0; k < n; k++) pd[k] = new ghidra.program.model.data.ParameterDefinitionImpl("a" + k, new ghidra.program.model.data.IntegerDataType(), null);
        sig.setArguments(pd); sig.setReturnType(new ghidra.program.model.data.IntegerDataType());
        sig.setCallingConvention("__stdcall");
        ghidra.program.model.pcode.HighFunctionDBUtil.writeOverride(fn, ins.getAddress(), sig);
      }
      pushes = 0;
    }
  }
}
