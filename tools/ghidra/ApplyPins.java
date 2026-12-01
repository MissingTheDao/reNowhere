// args: <pins file>. Pins the few listing facts Ghidra's auto-analysis does not settle the same way on every run (or on
// another edition's code order), so the decompile is reproducible: run after AddMissing.java, before DecompAll.java.
// Lines (hex addresses of this program, '#' comments):
//   data <addr> <1|2|4|->   an untyped data unit of that width at addr (Ghidra's default 1/2/4-byte type); '-' = no unit there
//   func +<addr> / -<addr>  a function that must / must not start at addr
// Order: function rows, re-analysis of the changed bodies, then the data rows last (analysis would re-infer widths).
// Hand-written (model held), reviewed.
import ghidra.app.script.GhidraScript; import ghidra.program.model.address.*; import ghidra.program.model.data.*;
import ghidra.program.model.listing.*; import ghidra.app.cmd.function.CreateFunctionCmd;
import ghidra.app.cmd.disassemble.DisassembleCommand; import java.nio.file.*; import java.util.*;
public class ApplyPins extends GhidraScript { public void run() throws Exception {
  List<String[]> rows = new ArrayList<>();
  for (String l : Files.readAllLines(Paths.get(getScriptArgs()[0]))) { l = l.trim();
    if (!l.isEmpty() && !l.startsWith("#")) rows.add(l.split("\\s+")); }
  Listing ls = currentProgram.getListing(); var fm = currentProgram.getFunctionManager();
  int data = 0, rm = 0, mk = 0, fail = 0;
  for (String pass : new String[] {"-", "+"}) for (String[] r : rows) {
    if (!r[0].equals("func") || !r[1].startsWith(pass)) continue;
    Address a = toAddr(Long.parseLong(r[1].substring(1), 16));
    try {
      if (pass.equals("-")) { if (fm.getFunctionAt(a) != null) { removeFunction(fm.getFunctionAt(a)); rm++; } }
      else if (fm.getFunctionAt(a) == null) {
        new DisassembleCommand(a, null, true).applyTo(currentProgram, monitor);
        if (new CreateFunctionCmd(a).applyTo(currentProgram, monitor) && fm.getFunctionAt(a) != null) mk++;
        else { fail++; println("ApplyPins: no function at " + a); } }
    } catch (Exception e) { fail++; println("ApplyPins: " + String.join(" ", r) + ": " + e); }
  }
  if (rm + mk > 0) analyzeChanges(currentProgram);
  for (String[] r : rows) {
    if (!r[0].equals("data")) continue;
    Address a = toAddr(Long.parseLong(r[1], 16));
    try {
      if (r[2].equals("-")) { Data d = ls.getDefinedDataAt(a); if (d != null) ls.clearCodeUnits(a, a, false); data++; continue; }
      int w = Integer.parseInt(r[2]);
      DataType t = w == 1 ? Undefined1DataType.dataType : w == 2 ? Undefined2DataType.dataType : Undefined4DataType.dataType;
      if (w != 1 && w != 2 && w != 4) throw new IllegalArgumentException("width " + w);
      ls.clearCodeUnits(a, a.add(w - 1), false);
      DataUtilities.createData(currentProgram, a, t, w, DataUtilities.ClearDataMode.CLEAR_ALL_CONFLICT_DATA);
      data++;
    } catch (Exception e) { fail++; println("ApplyPins: " + String.join(" ", r) + ": " + e); }
  }
  println("ApplyPins: data " + data + ", functions removed " + rm + " created " + mk + ", failed " + fail);
  if (fail > 0) throw new RuntimeException("ApplyPins: " + fail + " pins not applied");
}}
