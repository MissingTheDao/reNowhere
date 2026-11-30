// args: <function list (hex entry per line, # comments)> <outdir>: each listed function decompiled with the NaN terms kept
// (DecompileOptions NanIgnore None) to <outdir>/<entry>.c. tools/c2rs.py reads these beside the normal decompile to
// learn, per float comparison, whether the original's x87 compare is true or false on an unordered (NaN) result
// (review 2026-11-30 D2). Hand-written.
import ghidra.app.script.GhidraScript; import ghidra.app.decompiler.*; import ghidra.program.model.listing.*;
import java.io.*; import java.nio.file.*;
public class NanDecomp extends GhidraScript { public void run() throws Exception {
  String[] a = getScriptArgs(); new File(a[1]).mkdirs();
  DecompileOptions o = new DecompileOptions(); o.setMaxPayloadMBytes(64);   // as DecompAll.java
  o.setNanIgnore(DecompileOptions.NanIgnoreEnum.None);
  DecompInterface d = new DecompInterface(); d.setOptions(o); d.openProgram(currentProgram);
  for (String l : Files.readAllLines(Paths.get(a[0]))) { l = l.trim(); if (l.isEmpty() || l.startsWith("#")) continue;
    Function f = getFunctionAt(toAddr(Long.parseLong(l, 16))); if (f == null) { println("no function " + l); continue; }
    DecompileResults r = d.decompileFunction(f, 120, monitor);
    try (PrintWriter w = new PrintWriter(new FileWriter(new File(a[1], l + ".c")))) {
      w.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// failed: " + r.getErrorMessage()); } }
  d.dispose(); println("NanDecomp done");
}}
