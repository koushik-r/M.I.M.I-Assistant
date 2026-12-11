#!/usr/bin/env python3
"""Builds client/src-tauri/problems.json: the Programmer tab's static questions and test cases.

Every expected output is computed here by a reference solution, so the file cannot drift from the
statements. Run from the repo root:  python scripts/gen-problems.py
The first `samples` tests of each problem are shown to the learner; the rest stay hidden (the app only
ever reports pass/fail for those), so hard-coding the visible answers cannot pass.
"""
import json, os, random

random.seed(7)  # fixed: the generated file is stable between runs
P = []


def problem(pid, title, level_note, statement, inp, out, samples, tests, solve, starters_note=""):
    cases = [{"in": t if t.endswith("\n") else t + "\n", "out": solve(t)} for t in tests]
    P.append({"id": pid, "level": len(P) + 1, "title": title, "topic": level_note, "statement": statement,
              "input": inp, "output": out, "samples": samples, "tests": cases})


def lines(t): return t.strip("\n").split("\n")
def ints(t): return [int(x) for x in t.split()]


# 1 ---------------------------------------------------------------------------------------------
problem("add", "Add two numbers", "Basics: input, output, arithmetic",
        "Read two integers and print their sum.",
        "One line with two integers A and B, separated by a space. Each is between -10^18 and 10^18, so the sum fits in a 64-bit integer (long in Java, i64 in Rust).", "One integer: A + B.", 2,
        ["3 4", "10 25", "0 0", "-5 3", "-7 -8", "2000000000 2000000000", "-1000000000000000000 -1000000000000000000", "123456789 987654321"],
        lambda t: str(sum(ints(t))))

# 2 ---------------------------------------------------------------------------------------------
problem("evenodd", "Even or odd", "If / else",
        "Read one integer. Print Even if it is even, otherwise print Odd. (Zero is even. Mind the negative numbers.)",
        "One integer N.", "The word Even or Odd.", 2,
        ["4", "7", "0", "-3", "-8", "1", "1000000001", "-1000000000"],
        lambda t: "Even" if int(t) % 2 == 0 else "Odd")

# 3 ---------------------------------------------------------------------------------------------
problem("max3", "Biggest of three", "If / else if, comparing values",
        "Read three integers and print the largest one.",
        "One line with three integers A B C.", "The largest of the three.", 2,
        ["1 2 3", "9 4 6", "5 5 5", "-1 -2 -3", "7 7 2", "2 9 9", "0 -4 0", "-100000 10000 -1"],
        lambda t: str(max(ints(t))))

# 4 ---------------------------------------------------------------------------------------------
problem("sumn", "Sum from 1 to N", "Loops",
        "Read N and print 1 + 2 + ... + N. For N = 0 the answer is 0. Use a loop (or a formula, as long as it works for every N).",
        "One integer N, with 0 <= N <= 1000000.", "One integer: the sum.", 2,
        ["5", "10", "0", "1", "100", "99999", "1000000", "37"],
        lambda t: str(sum(range(1, int(t) + 1))))

# 5 ---------------------------------------------------------------------------------------------
problem("fizzbuzz", "FizzBuzz", "Loops with several conditions",
        "For every number from 1 to N print, on its own line: FizzBuzz if it is divisible by both 3 and 5, Fizz if only by 3, "
        "Buzz if only by 5, otherwise the number itself.",
        "One integer N, with 1 <= N <= 1000.", "N lines.", 1,
        ["5", "15", "1", "2", "3", "30", "100", "1000"],
        lambda t: "\n".join("FizzBuzz" if i % 15 == 0 else "Fizz" if i % 3 == 0 else "Buzz" if i % 5 == 0 else str(i) for i in range(1, int(t) + 1)))

# 6 ---------------------------------------------------------------------------------------------
def fact(n):
    r = 1
    for i in range(2, n + 1): r *= i
    return r


problem("factorial", "Factorial", "Loops, accumulating a result",
        "Read N and print N! (N factorial = 1 x 2 x ... x N, and 0! = 1). The answer always fits in a 64-bit signed integer.",
        "One integer N, with 0 <= N <= 20.", "One integer: N!.", 2,
        ["5", "0", "1", "3", "10", "12", "19", "20"],
        lambda t: str(fact(int(t))))

# 7 ---------------------------------------------------------------------------------------------
problem("reverse", "Reverse a string", "Strings",
        "Read one line of text and print it reversed. Spaces count as characters. The text only has ASCII characters.",
        "One line of text (it can contain spaces; it can be empty).", "The reversed line.", 2,
        ["hello", "Racecar", "a", "", "  two  spaces ", "Hello, World!", "12345", "ab cd ef"],
        lambda t: t.strip("\n")[::-1])

# 8 ---------------------------------------------------------------------------------------------
problem("vowels", "Count the vowels", "Strings, loops and conditions together",
        "Read one line of text and print how many vowels (a, e, i, o, u, in either upper or lower case) it contains.",
        "One line of ASCII text (it can be empty).", "One integer.", 2,
        ["hello world", "AEIOU", "rhythm", "", "Programming is FUN", "bcdfg", "The quick brown fox jumps over the lazy dog", "aaaAAAeee"],
        lambda t: str(sum(c in "aeiouAEIOU" for c in t.strip("\n"))))

# 9 ---------------------------------------------------------------------------------------------
problem("sortlist", "Sort a list", "Lists / arrays / vectors",
        "Read N and then N integers. Print them sorted from smallest to largest, separated by single spaces.",
        "Line 1: N (1 <= N <= 1000). Line 2: N integers.", "The sorted integers on one line.", 2,
        ["5\n5 2 9 1 7", "3\n1 2 3", "1\n42", "4\n3 3 1 1", "6\n-5 10 -20 0 7 -1", "5\n9 8 7 6 5", "2\n100 -100",
         "8\n4 -4 4 -4 0 0 2 -2"],
        lambda t: " ".join(map(str, sorted(ints(t)[1:]))))

# 10 --------------------------------------------------------------------------------------------
problem("distinct", "Count the distinct numbers", "Sets",
        "Read N and then N integers. Print how many different values appear among them.",
        "Line 1: N (1 <= N <= 20000). Line 2: N integers.", "One integer.", 2,
        ["5\n1 2 2 3 3", "3\n7 7 7", "4\n1 2 3 4", "1\n0", "6\n-1 1 -1 1 0 0", "10\n5 4 3 2 1 1 2 3 4 5",
         "20000\n" + " ".join(str(i % 1000) for i in range(20000)), "7\n1000000000 -1000000000 1000000000 5 5 5 -5"],
        lambda t: str(len(set(ints(t)[1:]))))

# 11 --------------------------------------------------------------------------------------------
def wordfreq(t):
    w = {}
    for x in t.split():
        w[x] = w.get(x, 0) + 1
    return "\n".join(f"{k} {w[k]}" for k in sorted(w))


problem("wordfreq", "Word frequency", "Maps / dictionaries",
        "Read one line of lowercase words separated by single spaces. For each different word print the word and how many times it "
        "appears, one per line as 'word count', in alphabetical order.",
        "One line of lowercase words (1 to 10000 words).", "One line per different word: word, a space, the count.", 2,
        ["the cat and the dog", "a", "b a b a b", "to be or not to be", "zebra apple zebra mango apple zebra",
         "x x x x x x x x x x", "one two three four five six seven eight nine ten",
         " ".join(random.choice(["red", "green", "blue", "cyan", "amber", "teal", "pink"]) for _ in range(500))],
        wordfreq)

# 12 --------------------------------------------------------------------------------------------
def balanced(s):
    st, pair = [], {")": "(", "]": "[", "}": "{"}
    for c in s:
        if c in "([{": st.append(c)
        elif c in ")]}":
            if not st or st.pop() != pair[c]: return "NO"
    return "NO" if st else "YES"


problem("brackets", "Balanced brackets", "Stacks",
        "Read one line made only of the characters ( ) [ ] { }. Print YES if every bracket is closed by the right kind in the right "
        "order, otherwise print NO. An empty line is balanced.",
        "One line of brackets (0 to 20000 characters).", "YES or NO.", 2,
        ["()", "([)]", "{[()]}", "", "(((", ")(", "([]){}[()]", "{[}", "(" * 10000 + ")" * 10000, "(" * 10000 + ")" * 9999 + "]"],
        lambda t: balanced(t.strip("\n")))

# 13 --------------------------------------------------------------------------------------------
def primes(n):
    if n < 2: return 0
    s = bytearray([1]) * (n + 1); s[0] = s[1] = 0
    for i in range(2, int(n ** .5) + 1):
        if s[i]: s[i * i::i] = bytearray(len(s[i * i::i]))
    return sum(s)


problem("primes", "Count the primes", "Nested loops, efficiency",
        "Read N and print how many prime numbers are less than or equal to N. The biggest tests are large enough that a very slow "
        "approach will time out (limit: 5 seconds), so think about how to avoid wasted work.",
        "One integer N, with 0 <= N <= 2000000.", "One integer.", 2,
        ["10", "2", "1", "0", "100", "7919", "100000", "2000000"],
        lambda t: str(primes(int(t))))

# per-language starter code (the learner only fills in the logic) ---------------------------------
STARTERS = {
    "python": "# Read from standard input, print to standard output.\n\n",
}

out = os.path.join(os.path.dirname(__file__), "..", "client", "src-tauri", "problems.json")
with open(out, "w", encoding="utf-8", newline="\n") as f:
    json.dump({"starters": STARTERS, "problems": P}, f, ensure_ascii=False, separators=(",", ":"))
print(f"{len(P)} problems, {sum(len(p['tests']) for p in P)} tests -> {os.path.normpath(out)}")
