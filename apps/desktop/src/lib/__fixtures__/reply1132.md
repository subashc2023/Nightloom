I'm sorry about the grading format. The rule is a one-sentence question beside every verdict, and last time I only gave bold labels. Here's the retry graded the right way:

## Retry graded
1. ✅ **How many physical address bits does 4 GB of memory need?** $4\text{ GB} = 2^2 \cdot 2^{30} = 2^{32}$, so **32 bits**.
2. ❌ **What does `lb` load when the byte at address 101 holds 200?** Your binary `11001000` is right, but you stopped there. The top bit is 1 and `lb` sign-extends, so the answer is $200 - 256 = \mathbf{-56}$. (`lbu` would give 200.)
3. ❌ **How far, and in which direction, does a beq with immediate `0xFFFA` move?** Hex letters are A = 10, B = 11, C = 12, D = 13, E = 14, F = 15. So $\texttt{0xFA} = 15 \cdot 16 + 10 = 250$, and $250 - 256 = -6$. That's **6 instructions**, and you still multiply by 4: **24 bytes backward**, measured from PC+4.

---

## Chunk 1 (updated): beq and j in the datapath

![Full single-cycle datapath with beq and jump (course deck slide 155)](/Users/swaraagsistla/Documents/ComputerScience/PersonalProjects/Nightloom/projects/ICS-51/.agents/notes/exam4/img/arch-155.png)

There are **two new control bits**:
- **Branch = 1** only for beq.
- **Jump = 1** only for j.

**How beq works, step by step.** Take `beq $t0, $t1, L` at PC = `0x00400020` with imm = `0xFFFE`.
1. PC+4 = `0x00400024`.
2. The ALU computes $t0 − $t1 (ALUOp = 01, subtract; ALUSrc = 0, since it compares two registers). If they're equal, the result is 0, so **Zero = 1**.
3. At the same time, the branch adder computes the target. `0xFFFE` is $-2$, times 4 is $-8$, so the target is $\texttt{0x00400024} - 8 = \texttt{0x0040001C}$.
4. **PCSrc = Branch AND Zero.** If both are 1, the next PC is the target. Otherwise it's PC+4.
5. beq writes nothing (RegWrite = 0, MemWrite = 0), so **RegDst and MemtoReg are X**.

**How j works.** The next PC is the top 4 bits of PC+4, followed by (address field × 4). For example, address field `0x0100010` gives $\texttt{0x0400040}$, so the PC becomes **`0x00400040`**. Jump = 1 overrides everything else, so ALUSrc, ALUOp and Branch are all X.

**"Stuck-at" problems** (the sample exam's format): one control wire is frozen at a value for *every* instruction. Trace the code normally and override only that wire. One fact you need: register port A2 always reads rt (bits 20:16), even for I-type instructions.

**Memory tables** on these problems: each address holds the decimal value shown, and `lw` just takes the value at that address.

## Diagnostics (one exam sub-part each)
1. **Control bits.** Give RegDst, RegWrite, ALUSrc, MemWrite, MemtoReg, Branch and Jump for **`beq`** and for **`sw`**. (HW8 asks sw this exact way.) Derive them from the rules; don't recall them.
2. **beq next PC.** `beq $s0, $s1, Loop` is at PC = `0x00400100` with imm = `0xFFFC`. What's the next PC if \$s0 = \$s1 = 9? What if \$s1 = 10 instead?
3. **Stuck-at trace.** **ALUSrc is stuck at 0.** Registers: \$t0 = 8, \$t1 = 3, \$t2 = 12. Memory (decimal): 20 → 5, 21 → 7, 22 → 9, 23 → 40, 24 → 2.
   ```
   addi $t0, $t1, 4
   lw   $t2, 0($t0)
   ```
   What are \$t0 and \$t2 at the end? Hint: with ALUSrc stuck at 0, where does the ALU's second input come from instead of the immediate?