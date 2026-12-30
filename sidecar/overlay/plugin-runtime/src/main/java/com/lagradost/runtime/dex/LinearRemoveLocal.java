/*
 * dex2jar - Tools to work with android .dex and java .class files
 * Copyright (c) Panxiaobo and the dex2jar contributors
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * Changed for CloudStream, 2026: this is com.googlecode.dex2jar.ir.ts.RemoveLocalFromSSA of dex2jar
 * 2.4.38. removeLoopFromPhi keeps one answer for each phi instead of the set of all locals that reach
 * it, and removed locals leave the method's list in one pass instead of one search each.
 */
package com.lagradost.runtime.dex;

import com.googlecode.dex2jar.ir.IrMethod;
import com.googlecode.dex2jar.ir.expr.Local;
import com.googlecode.dex2jar.ir.expr.Value;
import com.googlecode.dex2jar.ir.expr.Value.VT;
import com.googlecode.dex2jar.ir.stmt.AssignStmt;
import com.googlecode.dex2jar.ir.stmt.LabelStmt;
import com.googlecode.dex2jar.ir.stmt.Stmt;
import com.googlecode.dex2jar.ir.stmt.Stmt.ST;
import com.googlecode.dex2jar.ir.stmt.StmtList;
import com.googlecode.dex2jar.ir.ts.Cfg;
import com.googlecode.dex2jar.ir.ts.StatedTransformer;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Removes the copies and the phis with a single source from a method in SSA form, with the same result
 * as dex2jar's own step but in linear instead of quadratic time: Kotlin's larger coroutines have
 * thousands of phis, and this step alone took half of a big plugin's conversion.
 * <p>
 * dex2jar collects for every phi all locals that can reach it, only to ask whether exactly one of them
 * is not a phi. Here each phi keeps just that answer: none yet, one, or many. Stateless.
 */
final class LinearRemoveLocal extends StatedTransformer {

    /** A phi and what reaches it, itself or through other phis, that is not a phi. */
    private static final class Phi {
        final Local local;
        final List<Phi> children = new ArrayList<>();
        /** The one local that does; null when there is none yet, or more than one. */
        Local only;
        boolean many;

        Phi(Local local) {
            this.local = local;
        }

        /** Whether this phi now knows more than before; it can only twice, so the search ends. */
        boolean reachedBy(Local source) {
            if (many || source == only) {
                return false;
            }
            many = only != null;
            only = many ? null : source;
            return true;
        }

        boolean learnsFrom(Phi parent) {
            if (!parent.many) {
                return parent.only != null && reachedBy(parent.only);
            }
            boolean isNew = !many;
            many = true;
            only = null;
            return isNew;
        }
    }

    @Override
    public boolean transformReportChanged(IrMethod method) {
        List<AssignStmt> assigns = copiesOf(method.stmts);
        List<LabelStmt> phiLabels = method.phiLabels;
        Map<Local, Local> toReplace = new HashMap<>();
        boolean changed = true;
        while (changed) {
            changed = false;
            if (removeLoopFromPhi(phiLabels, toReplace)) {
                fixReplace(toReplace);
                replacePhi(phiLabels, toReplace);
            }
            while (simplePhi(phiLabels, toReplace)) {
                fixReplace(toReplace);
                replacePhi(phiLabels, toReplace);
            }
            while (simpleAssign(phiLabels, assigns, toReplace, method.stmts)) {
                fixReplace(toReplace);
                for (AssignStmt as : assigns) {
                    as.setOp2(replacementOf(as.getOp2(), toReplace));
                }
                changed = true;
            }
            replacePhi(phiLabels, toReplace);
        }
        if (toReplace.isEmpty()) {
            return false;
        }
        method.locals.removeIf(toReplace::containsKey);
        replaceUses(method.stmts, toReplace);
        return true;
    }

    /** The statements that only copy a local into another. */
    private static List<AssignStmt> copiesOf(StmtList stmts) {
        List<AssignStmt> copies = new ArrayList<>();
        for (Stmt p = stmts.getFirst(); p != null; p = p.getNext()) {
            if (p.st == ST.ASSIGN && ((AssignStmt) p).getOp1().vt == VT.LOCAL && ((AssignStmt) p).getOp2().vt == VT.LOCAL) {
                copies.add((AssignStmt) p);
            }
        }
        return copies;
    }

    private static Value replacementOf(Value value, Map<Local, Local> toReplace) {
        Local by = toReplace.get(value);
        return by == null ? value : by;
    }

    private static void replaceUses(StmtList stmts, Map<Local, Local> toReplace) {
        Cfg.travelMod(stmts, new Cfg.TravelCallBack() {
            @Override
            public Value onAssign(Local v, AssignStmt as) {
                return v;
            }

            @Override
            public Value onUse(Local v) {
                return replacementOf(v, toReplace);
            }
        }, true);
    }

    /** A phi that only one local reaches is that local, also when phis of a loop refer to each other. */
    private static boolean removeLoopFromPhi(List<LabelStmt> phiLabels, Map<Local, Local> toReplace) {
        if (phiLabels == null) {
            return false;
        }
        Map<Local, Phi> phis = new HashMap<>();
        for (LabelStmt label : phiLabels) {
            for (AssignStmt assign : label.phis) {
                phis.put((Local) assign.getOp1(), new Phi((Local) assign.getOp1()));
            }
        }
        findSources(phiLabels, phis);
        Set<Value> toDelete = new HashSet<>();
        for (Phi phi : phis.values()) {
            if (phi.only != null) {
                toReplace.put(phi.local, phi.only);
                toDelete.add(phi.local);
            }
        }
        for (Iterator<LabelStmt> it = phiLabels.iterator(); it.hasNext();) {
            LabelStmt label = it.next();
            label.phis.removeIf(assign -> toDelete.contains(assign.getOp1()));
            dropWithoutPhis(label, it);
        }
        return !toDelete.isEmpty();
    }

    private static void findSources(List<LabelStmt> phiLabels, Map<Local, Phi> phis) {
        ArrayDeque<Phi> learned = new ArrayDeque<>();
        for (LabelStmt label : phiLabels) {
            for (AssignStmt assign : label.phis) {
                Phi phi = phis.get((Local) assign.getOp1());
                for (Value op : assign.getOp2().getOps()) {
                    Phi parent = phis.get((Local) op);
                    if (parent != null) {
                        parent.children.add(phi);
                    } else if (phi.reachedBy((Local) op)) {
                        learned.add(phi);
                    }
                }
            }
        }
        while (!learned.isEmpty()) {
            Phi parent = learned.poll();
            for (Phi child : parent.children) {
                if (child.learnsFrom(parent)) {
                    learned.add(child);
                }
            }
        }
    }

    private static void dropWithoutPhis(LabelStmt label, Iterator<LabelStmt> labels) {
        if (label.phis.isEmpty()) {
            label.phis = null;
            labels.remove();
        }
    }

    /** Each phi with one source besides itself. */
    private static boolean simplePhi(List<LabelStmt> phiLabels, Map<Local, Local> toReplace) {
        boolean changed = false;
        if (phiLabels == null) {
            return false;
        }
        Set<Value> sources = new HashSet<>();
        for (Iterator<LabelStmt> it = phiLabels.iterator(); it.hasNext();) {
            LabelStmt label = it.next();
            for (Iterator<AssignStmt> it2 = label.phis.iterator(); it2.hasNext();) {
                AssignStmt phi = it2.next();
                sources.addAll(Arrays.asList(phi.getOp2().getOps()));
                sources.remove(phi.getOp1());
                if (sources.size() == 1) {
                    it2.remove();
                    changed = true;
                    toReplace.put((Local) phi.getOp1(), (Local) sources.iterator().next());
                }
                sources.clear();
            }
            dropWithoutPhis(label, it);
        }
        return changed;
    }

    /** Each copy whose target no phi uses. */
    private static boolean simpleAssign(List<LabelStmt> phiLabels, List<AssignStmt> assigns, Map<Local, Local> toReplace, StmtList stmts) {
        Set<Value> usedInPhi = new HashSet<>();
        if (phiLabels != null) {
            for (LabelStmt label : phiLabels) {
                for (AssignStmt phi : label.phis) {
                    usedInPhi.addAll(Arrays.asList(phi.getOp2().getOps()));
                }
            }
        }
        return assigns.removeIf(as -> {
            if (usedInPhi.contains(as.getOp1())) {
                return false;
            }
            stmts.remove(as);
            toReplace.put((Local) as.getOp1(), (Local) as.getOp2());
            return true;
        });
    }

    private static void replacePhi(List<LabelStmt> phiLabels, Map<Local, Local> toReplace) {
        if (phiLabels == null) {
            return;
        }
        Set<Value> sources = new HashSet<>();
        for (LabelStmt label : phiLabels) {
            for (AssignStmt phi : label.phis) {
                for (Value op : phi.getOp2().getOps()) {
                    sources.add(replacementOf(op, toReplace));
                }
                sources.remove(phi.getOp1());
                phi.getOp2().setOps(sources.toArray(new Value[0]));
                sources.clear();
            }
        }
    }

    /** Has every local replaced by the last of a row of replacements. */
    private static void fixReplace(Map<Local, Local> toReplace) {
        List<Map.Entry<Local, Local>> entries = new ArrayList<>(toReplace.entrySet());
        entries.sort(Comparator.comparingInt(e -> e.getKey().lsIndex));
        boolean changed = true;
        while (changed) {
            changed = false;
            for (Map.Entry<Local, Local> e : entries) {
                Local by = toReplace.get(e.getValue());
                if (by != null && by != e.getValue()) {
                    changed = true;
                    e.setValue(by);
                }
            }
        }
    }
}
