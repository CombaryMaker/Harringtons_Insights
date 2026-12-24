# Harrington Insights

> **PATENT PENDING.** Harrington's Sets and its derivatives are the subject of U.S. Provisional Applications 64/205,973 (24 Nov 2026), 64/192,843 and 64/202,352. Copies of the affected tools already published here under the MIT License remain under it as published; their open-source availability ends on **24 November 2027**, after which use of the patent-pending methods requires a license from Michael Hugh Harrington wherever patent rights have been granted. Which tools are affected, and which are not: [`PATENT-NOTICE.txt`](PATENT-NOTICE.txt).

Compression improvements by **Michael Harrington**, built under two rules:

>1)  **The no-pain rule:** no loss of compression or decode time is allowed, only gains to either or both.
>2)  **The Big Gain rule:** A loss in one category can be offset by a sufficiently large enough gain in the other.

This repository has three tools:

| Tool | What it is | Output |
|---|---|---|
| **HCM v3.3** (`hcm/`) | Harrington Compression Method, v3 engine plus the Harrington Insights | `.hcm` |
| **bzip2-hi** (`bzip2-hi/`) | bzip2 with a smarter encoder | standard `.bz2` (any bzip2 decodes it) |
| **xz-hi** (`xz-hi/`) | xz with a per-file settings search | standard `.xz` (any xz decodes it) |

## The Harrington Exchange

**Code:** [`src/harrington-exchange/`](src/harrington-exchange/) · **Results:** [`src/harrington-exchange/results/`](src/harrington-exchange/results/) · Book Chapter 15

The Harrington Exchange renames the K most common J-bit values to targets chosen by their prefix class (the swap, split at bit S), then splits the data into two streams, the high S bits and the reversed low bits, and compresses each with zstd -19. It works at any bit width up to 24. `he3.py` is the encoder and decoder; `he3dec.c` and `he3dec2.c` are compiled decoders.

| File | Exchange | Split only | Rename only | Other |
|---|---|---|---|---|
| Synthetic 12-bit | **324,507 B** | 368,065 B | 399,859 B | unpack16 + shuffle 368,027 B |
| NIST biased bits | **19,722 B** | 22,375 B | 25,909 B | xz 21,772 B; bitshuffle 22,558 B |

Decode time on the 12-bit file is 5.1 ms (zstd alone 0.89 ms). Order-0 rANS beats the Exchange on all four test files (12-bit 323,335 B, bits 17,925 B), and the Exchange loses on x-ray, MR and EEG data. The Exchange → Blosc2 hybrid gives 324,765 B at 0.69 ms against Blosc2's best of 360,045 B at 0.76 ms.

## The book and the research code

- **Book:** [`Harringtons-Insights.pdf`](Harringtons-Insights.pdf) — *Harrington's Insights: Improvements, Concepts, Strategies, Successes and Failures in Data Compression*.
- **Best results charts:** [`benchmarks/charts-2026-10-29/Harrington-Best-Results-Full.pdf`](benchmarks/charts-2026-10-29/Harrington-Best-Results-Full.pdf) — every tool built or modified here (originals, modifieds, mutants) against the stock tools on each standard benchmark; also in the book as Appendix G.
- **Research source code:** [`src/`](src/) — hcmx (HCM v3.3 + ternary pointer + HCM-Bin), the Harrington Exchange and its Blosc2 hybrid, the baseline comparisons and the record-delta benchmark. See [`src/README.md`](src/README.md).

## Forum write-ups (31 Oct 2026)

Six standalone documents, each with results tables, the latest code and the MIT licence: [`docs/forum/`](docs/forum/) —
Harrington Sets, HCM v3.6, the -hi tools, record-length delta, hs_zstd (vs pzstd) and paq8px on all cores.
Supporting code and raw desktop results: [`src/hs-zstd/`](src/hs-zstd/), [`src/paq8px-sets/`](src/paq8px-sets/),
[`src/pigz-race/`](src/pigz-race/), wrapper 1.4 in [`src/hs-wrap/`](src/hs-wrap/).

## Naming note (30 October 2026)

The "ternary pointer" is now called the **candidate escape flag**, and the "Combary activity map" is now the **change map**; Combary is presented as motivation, not as a method. Code and results are unchanged. See [`docs/NAMING-NOTE.txt`](docs/NAMING-NOTE.txt).

## Credits

HCM is close to the work of others and is built on it. Its overall design follows Matt Mahoney's lpaq1; its record contexts relate to the paq8 record model; its hash-table layout and adaptive counters follow lpaq and ZPAQ; its arithmetic coder follows Witten, Neal and Cleary (1987); and its exp()/log() table routines come from Arm Optimized Routines. Michael Harrington's contributions are the additions built on that engine (book Chapters 10 to 12) and Harrington Sets, all offered free under the MIT License for use in the original tools. The modified tools (xz-hi, zpaq-hi, bzip2-hi and the rest) are the original authors' software with marked changes. Full credits: [`CREDITS.txt`](CREDITS.txt) and book Section 1.8.

## Harrington Sets: multi-core for single-core compressors (original method)

Harrington Sets (HCM v3.6.1, commands `s` fast / `t` max) lets compressors that have always run on one core use every core. The file is read in 64 KB windows measured on the spot; windows of the same kind are gathered from anywhere in the file into their own streams; random or already-compressed windows are excluded to a raw set through a layered exclusion map that keeps every window's exact position; each stream gets its own model and its own core. It works on any data with no format description. The grouping step itself is established work: byte-frequency fingerprints and their clustering come from McDaniel and Heydari (2003) and Li, Wang, Stolfo and Herzog (2005, "fileprints"); what Sets add is using those groups inside one file as separate block streams on separate cores. Other neighbours (equal-chunk parallel blocks, file grouping by extension, OpenZL, Logzip) work differently. Results (2 cores): HCM on samba decodes 1.73x faster for +0.16% size; lpaq1-h 1.6-1.9x faster. Full write-up: [`docs/Harrington-Sets.txt`](docs/Harrington-Sets.txt); book Section 10.9. Parallel zstd decompression: [`hs_zstd/`](hs_zstd/). Applied to Wireshark: [`hs_shark/`](hs_shark/) runs tshark on every core with identical output (2.9x on a 6-core desktop, 1 Nov 2026). Update 1 Nov 2026: after Andrew Goodwin's review the raw exclusion rule is off by default in hs_zstd 1.3 (it cost 9-31% on random-looking data that repeats), and a run-smoothing bug he found is fixed in every Sets build (hs_zstd 1.3, hs_wrap 1.5, HCM v3.6.1); measured against plain block splitting, Sets are 9% smaller on data whose type switches every 1 MB and equal on Silesia ([`src/hs-zstd/ablation-1.3/`](src/hs-zstd/ablation-1.3/)).

## Results: Canterbury Corpus (all 11 files)

Sizes in bytes. Every file was decoded back and compared byte for byte.

| File | HCM v3 → **v3.3** | bzip2 -9 → **bzip2-hi** | xz -9e → **xz-hi** |
|---|---|---|---|
| alice29.txt | 37,342 → **36,636** | 43,202 → **43,139** | 48,528 → **48,472** |
| asyoulik.txt | 34,757 → **34,348** | 39,569 → **39,545** | 44,592 → **44,448** |
| cp.html | 6,451 → **6,437** | 7,624 → **7,585** | 7,652 → **7,616** |
| fields.c | 2,485 → 2,485 | 3,039 → **2,976** | 3,032 → **2,996** |
| grammar.lsp | 1,047 → 1,047 | 1,283 → **1,235** | 1,292 → **1,264** |
| kennedy.xls | 53,899 → **18,680** | 130,280 → **120,482** | 51,868 → **23,656** |
| lcet10.txt | 91,997 → **89,345** | 107,706 → **107,507** | 119,488 → **118,892** |
| plrabn12.txt | 129,146 → **125,047** | 145,577 → **145,289** | 165,456 → **165,276** |
| ptt5 | 45,083 → **28,125** | 49,759 → **49,599** | 39,860 → **39,052** |
| sum | 10,930 → **9,822** | 12,909 → **12,845** | 9,500 → **9,384** |
| xargs.1 | 1,464 → 1,464 | 1,762 → **1,697** | 1,812 → **1,776** |
| **All 11: 1,000,000 bits down to** | 147,504 → **125,743** | 193,081 → **189,235** | 175,424 → **164,663** |
| **Decode time, all 11 files** | 2.36 s → 2.35 s | 59.7 ms → **55.4 ms** | 32.1 ms → **24.8 ms** |

No file got bigger and no tool decodes slower. Decode times were measured on the same machine
(HCM: whole program, median of 9 runs, same compiler flags for both; bzip2 and xz: the stock
libbz2 / liblzma decoders run in-process, median of many runs). Only compression takes longer,
because the encoders try more options.

## The Harrington Insights

1. **Automatic record length.** A byte value that repeats at the same spacing three times in a row
   votes for that spacing; enough votes fix the record length (13 bytes for kennedy.xls, 216 for ptt5).
2. **Record contexts for binary files (HCM).** Once the record length is known, slots that only help
   text (the word contexts and the order-8 context) switch to "the bytes in the rows above".
   Same number of contexts, so the same work per byte.
3. **Line-position context for text (HCM).** In text files the order-6 slot becomes
   column-in-line + letters-so-far + class of the last byte.
4. **Word-position mixer weights (HCM).** The mixer picks its weights by position inside the word.
5. **Keep the better of two (HCM).** Each file is compressed with v3 and with v3.3; the smaller is
   kept, so no file is ever worse than v3. v3.3 still reads v3 and v2 files.
6. **Record length → xz delta filter (xz-hi).** The detected record length is offered to xz as a
   delta-filter distance; this more than halves kennedy.xls. Per file, xz-hi also searches
   lc/lp/pb, match effort, BCJ filters for executables, sizes the dictionary to the file and uses
   a CRC32 check.
7. **Search instead of rules of thumb (bzip2-hi).** For every block, the encoder tries 2-6 Huffman
   tables, 4/8/16/32 refinement passes, code-length limits 17 and 20 (both legal), and three
   starting splits, and writes the cheapest. Per file it also picks the best block size.

## Using it

**HCM (Windows):** drag a file onto `hcm/HCM.exe` (fast) or `hcm/HCM-Max.exe` (max). It writes
`NAME.hcm` next to the original after checking it decodes back. Drag a `.hcm` file on to restore it.

**Building HCM:** `clang++ -O2 -ffp-contract=off -o hcm hcm/hcm.cpp`
Command line: `hcm c IN OUT` (fast), `hcm x IN OUT` (max), `hcm d IN OUT` (restore).

**bzip2-hi:** build `bzip2-hi/source` (see its COMPILING.md, or
`gcc -O2 -DBZ_UNIX=1 blocksort.c huffman.c crctable.c randtable.c compress.c decompress.c bzlib.c bzip2.c -o bzip2`
after copying `bz_version.h.in` to `bz_version.h`), then `bz2_hi.py INPUT`.
The only changed file is `compress.c`; see `compress.c.patch`.

**xz-hi:** `python3 xz-hi/xz_hi.py INPUT` (uses Python's built-in lzma module).

## Licenses

- `RustyFiles-Speed-Upgrade/`: a speed upgrade for the open source file manager rustyfiles ([download for Windows](https://github.com/CombaryMaker/Harringtons_Insights/raw/main/RustyFiles-Speed-Upgrade/RustyFiles-Speed-Upgrade-Windows.zip)). The original code is MIT, copyright Özer Güzel. The changes are NOT MIT: copyright (c) 2026 Michael Hugh Harrington, Patent Pending; free for personal use and non-commercial research, commercial use needs a license. See `RustyFiles-Speed-Upgrade/NOTICE.txt`.
- HCM and the xz-hi / benchmark scripts: MIT, Copyright (c) 2026 Michael Harrington (see `LICENSE`).
- `H-Deflate/`: MIT (from 7 November 2026; previously Patent Pending). See `H-Deflate/LICENSE.txt`.
- `HX/`: NOT MIT. Copyright (c) 2026 Michael Hugh Harrington, all rights reserved, Patent Pending (U.S. Provisional App. 64/192,843). Free for personal use by individuals and for non-commercial research, peer review and scientific study; commercial use needs a license. See `HX/LICENSE.txt`.
- `bzip2-hi/source`: altered version of bzip2 by Julian Seward; bzip2's own license applies
  (`bzip2-hi/source/COPYING`). It is plainly marked as altered and is not the original bzip2.
- xz-hi uses liblzma from XZ Utils through Python; no XZ Utils code is included.
