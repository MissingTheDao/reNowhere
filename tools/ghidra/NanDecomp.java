// args: <function list (hex entry per line, # comments)> <outdir>: each listed function decompiled with the NaN terms kept
// (DecompileOptions NanIgnore None) to <outdir>/<entry>.c. tools/c2rs.py reads these beside the normal decompile to
// learn, per float comparison, whether the original's x87 compare is true or false on an unordered (NaN) result
// (review 2026-11-30 D2). Hand-written.
import ghidra.app.script.GhidraScript; import ghidra.app.decompiler.*; import ghidra.program.model.listing.*;
import java.io.*; import java.nio.file.*;
public class NanDecomp extends GhidraScript {
  // a line at most every 20 s, so the build's watchdog on a quiet log sees a slow PC working (review 2026-12-23)
  long beat = 0;
  void at(String f) { long n = System.currentTimeMillis(); if (n - beat > 20000) { beat = n; println("at " + f); } }
 public void run() throws Exception {
  String[] a = getScriptArgs(); new File(a[1]).mkdirs(); final int limit = Integer.parseInt(System.getenv().getOrDefault("RENOWHERE_DECOMPILE_SECONDS", "120"));
  DecompileOptions o = new DecompileOptions(); o.setMaxPayloadMBytes(64);   // as DecompAll.java
  o.setNanIgnore(DecompileOptions.NanIgnoreEnum.None);
  DecompInterface d = new DecompInterface(); d.setOptions(o); d.openProgram(currentProgram);
  for (String l : Files.readAllLines(Paths.get(a[0]))) { l = l.trim(); if (l.isEmpty() || l.startsWith("#")) continue;
    Function f = getFunctionAt(toAddr(Long.parseLong(l, 16))); if (f == null) { println("no function " + l); continue; }
    at(l); DecompileResults r = d.decompileFunction(f, limit, monitor);
    if (!r.decompileCompleted()) println("INCOMPLETE " + l + (r.isTimedOut() ? " time limit" : " error"));
    try (PrintWriter w = new PrintWriter(new FileWriter(new File(a[1], l + ".c")))) {
      w.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// failed: " + r.getErrorMessage()); } }
  d.dispose(); println("NanDecomp done");
}}
