FLS FILE - FASTER, LEANER, SMARTER - PATENT PENDING
Michael Hugh Harrington, 24 December 2026

WHAT IT IS
FLS File is a file manager for Windows. It is based on the open source program rustyfiles by
Özer Güzel (MIT License), which is known for its speed. FLS File makes the sorting, filtering
and name searching faster and gives the same results as the original.
Original program: https://github.com/gelenmedya/rustyfiles (version 1.3.4, commit d45341583)
FLS File is separate. It is not made or endorsed by the rustyfiles project.

DOWNLOAD FOR WINDOWS
The beta program for 64-bit Windows is in its final check and will be posted here.

RESULT: SORTING, FILTERING AND SEARCHING
86 races against the original: 84 faster, 2 even, 0 slower.
  Sort by name                     2.4 to 5.2 times as fast
  Sort by date                     3.2 to 4.5 times as fast
  Sort by type                     1.7 to 4.9 times as fast
  Sort by size                     1.2 to 3.0 times as fast
  Name index matching              1.0 to 19.7 times as fast
  Subfolder search matching        1.1 to 3.9 times as fast
  Filter box                       1.0 to 5.6 times as fast
  Open/Save dialog file types      1.0 to 7.9 times as fast
  Type-ahead                       1.2 to 3.1 times as fast

RESULT: OPENING A FOLDER ON WINDOWS
A tie. FLS File does not open folders noticeably faster. Sorting is a small part of opening
a folder; the rest is starting the program, reading the disk and drawing the window.

  Folder                          Sorted by   Original    FLS File    FLS File's time
  25,492 real files               Name        257.7 ms    257.4 ms     99.9%
  25,492 real files               Date        273.7 ms    274.1 ms    100.1%
  25,492 real files               Type        275.1 ms    274.6 ms     99.8%
  100,000 files (the project's    Name        289.8 ms    274.4 ms     94.7%
  own speed-test folder)          Date        289.0 ms    291.2 ms    100.8%
                                  Type        275.3 ms    291.1 ms    105.8%

The two largest gaps, one each way, are about one screen refresh. Processor time was lower with
FLS File in all 6 tests, by 2% to 7%.

Measured with the project's own speed test: from starting the program to the window standing
still, median of 11 runs each, taking turns, after a warm-up. Both programs were built the same
way from source. Machine: AMD Ryzen 5 7500X3D, 16 GB, SSD, Windows 11 Home.

HOW IT WORKS
The original sorts by comparing files two at a time. FLS File gives every file one number
for each question (folder or file, date, name) and sorts the numbers. Only the files that a
question could not separate drop to the next level, and names are read eight characters'
worth at a time in the same way. This follows Harrington's Sets and cascades (Patent
Pending). Searching uses known techniques: it looks for the two rarest letters of the text 16
places at a time, and sweeps the whole list of names in one pass.

WHAT WAS TESTED
- Real public folders only: TypeScript test results (25,492 files in one folder), the Linux
  source tree (104,756 items), doocs/leetcode (43,246 items, some Chinese names) and
  imhuay/studies (1,551 items, a third with Chinese names).
- Every sort order, direction and folder setting was compared with the original on all four.
- The project's own core tests pass (600 plus 6). A new test also tried 60,000 random lists.
- Times are the median of 21 or 41 runs, original and upgrade alternating.
- Machine: cloud Linux server, Intel Xeon 2.30 GHz, 2 cores.

SCOPE
- The 86 races time the sorting, filtering and matching steps on their own, on Linux.
- The project's Windows search tests give the same result for both versions under a Windows
  emulator: 39 pass, and the same 2 fail in the original and in FLS File.
- The folder opening times and the Windows Security scan (no threats found) were done on the
  same speed changes before the program was renamed FLS File. The renamed program has a new
  name, logo and links; its sorting and searching code is the same.
- Files with exactly the same name and details, which can appear when several folders are
  listed together, now keep the order they arrived in. The original left that order open.

FILES
  fls-file-speed-changes.patch     all speed changes, to apply to commit d45341583
  changed-files                    the full changed source files
  test-harness                     the race program (expects the original in ../orig and the
                                   upgraded copy in ../src; the original's version number
                                   must be changed so both can be built together)
  NOTICE.txt                       ownership and patent notice

EVERY RACE (times in milliseconds)
TypeScript test results (one folder): 25492 entries, 0 not plain ASCII
  median                                 original         ours
  make the entries                       2.469 ms     2.188 ms    1.13x
  sort by name                          12.893 ms     3.805 ms    3.39x
  sort by name, Z to A                  12.845 ms     3.740 ms    3.43x
  sort by type                          12.637 ms     5.738 ms    2.20x
  sort by size                           7.708 ms     6.427 ms    1.20x
  sort by date                          34.307 ms     9.000 ms    3.81x
  sort by type, then size                8.304 ms     6.497 ms    1.28x
  sort by name, already in order         7.860 ms     4.565 ms    1.72x
  filter box "errors" (4185 hits)        3.320 ms     1.268 ms    2.62x
  name index "errors"                    2.635 ms     0.310 ms    8.51x
  subfolder search "errors"              2.350 ms     1.105 ms    2.13x
  filter box "es5" (382 hits)            3.271 ms     1.100 ms    2.97x
  name index "es5"                       2.683 ms     0.136 ms   19.73x
  subfolder search "es5"                 2.560 ms     0.861 ms    2.97x
  filter box "*.types" (7356 hits)       2.695 ms     1.597 ms    1.69x
  open/save dialog type "*.types"       10.111 ms     2.271 ms    4.45x
  subfolder search "*.types"             2.372 ms     1.343 ms    1.77x
  filter box "a*es5*.js" (10 hits)       0.953 ms     0.867 ms    1.10x
  open/save dialog type "a*es5*.js"      6.792 ms     0.864 ms    7.86x
  subfolder search "a*es5*.js"           1.433 ms     0.868 ms    1.65x
  type-ahead, name not there             1.511 ms     0.647 ms    2.34x
  260 result checks against the original: all the same
Linux source tree (with subfolders): 104756 entries, 0 not plain ASCII
  median                                 original         ours
  make the entries                      13.185 ms    10.298 ms    1.28x
  sort by name                          61.113 ms    23.068 ms    2.65x
  sort by name, Z to A                  59.855 ms    22.786 ms    2.63x
  sort by type                          61.141 ms    22.367 ms    2.73x
  sort by size                          30.462 ms    22.009 ms    1.38x
  sort by date                          43.094 ms    13.670 ms    3.15x
  sort by folder path                   24.216 ms    10.977 ms    2.21x
  sort by type, then size               33.423 ms    16.769 ms    1.99x
  sort by name, already in order        24.938 ms    21.156 ms    1.18x
  filter box "driver" (365 hits)         4.423 ms     3.721 ms    1.19x
  name index "driver"                    2.157 ms     0.200 ms   10.77x
  subfolder search "driver"              4.127 ms     2.373 ms    1.74x
  filter box "usb" (879 hits)            4.475 ms     3.916 ms    1.14x
  name index "usb"                       2.322 ms     0.220 ms   10.57x
  subfolder search "usb"                 4.559 ms     2.705 ms    1.69x
  filter box "*.c" (38169 hits)          5.176 ms     4.125 ms    1.25x
  open/save dialog type "*.c"           15.913 ms     3.961 ms    4.02x
  subfolder search "*.c"                 4.822 ms     2.974 ms    1.62x
  filter box "ext:dts imx" (686 hits)     2.329 ms     2.329 ms    1.00x
  subfolder search "ext:dts imx"         1.488 ms     1.384 ms    1.08x
  type-ahead, name not there             4.078 ms     1.690 ms    2.41x
  259 result checks against the original: all the same
doocs/leetcode (with subfolders): 43246 entries, 289 not plain ASCII
  median                                 original         ours
  make the entries                       3.447 ms     2.771 ms    1.24x
  sort by name                          12.487 ms     5.210 ms    2.40x
  sort by name, Z to A                  11.467 ms     4.428 ms    2.59x
  sort by type                           9.597 ms     5.733 ms    1.67x
  sort by size                          17.976 ms     6.239 ms    2.88x
  sort by date                          18.014 ms     5.594 ms    3.22x
  sort by folder path                    9.024 ms     4.599 ms    1.96x
  sort by type, then size               15.851 ms     6.050 ms    2.62x
  sort by name, already in order         3.509 ms     1.805 ms    1.94x
  filter box "solution" (26362 hits)     1.198 ms     1.114 ms    1.08x
  name index "solution"                  0.470 ms     0.176 ms    2.67x
  subfolder search "solution"            1.355 ms     0.914 ms    1.48x
  filter box "readme" (8830 hits)        1.320 ms     1.075 ms    1.23x
  name index "readme"                    0.508 ms     0.173 ms    2.94x
  subfolder search "readme"              1.555 ms     0.858 ms    1.81x
  filter box "*.md" (8838 hits)          1.793 ms     1.155 ms    1.55x
  open/save dialog type "*.md"           6.699 ms     1.107 ms    6.05x
  subfolder search "*.md"                1.765 ms     0.936 ms    1.89x
  filter box "数组" (24 hits)              1.638 ms     0.775 ms    2.11x
  open/save dialog type "数组"             7.740 ms     7.504 ms    1.03x
  subfolder search "数组"                  1.884 ms     0.485 ms    3.89x
  filter box "*题*" (79 hits)             5.908 ms     1.065 ms    5.55x
  open/save dialog type "*题*"            8.033 ms     7.649 ms    1.05x
  subfolder search "*题*"                 1.726 ms     0.683 ms    2.53x
  type-ahead, name not there             1.573 ms     0.501 ms    3.14x
  265 result checks against the original: all the same
imhuay/studies (with subfolders): 1551 entries, 504 not plain ASCII
  median                                 original         ours
  make the entries                       0.109 ms     0.083 ms    1.31x
  sort by name                           1.326 ms     0.258 ms    5.14x
  sort by name, Z to A                   1.327 ms     0.256 ms    5.18x
  sort by type                           1.292 ms     0.262 ms    4.93x
  sort by size                           0.148 ms     0.049 ms    3.02x
  sort by date                           1.358 ms     0.299 ms    4.54x
  sort by folder path                    1.172 ms     0.258 ms    4.54x
  sort by type, then size                0.257 ms     0.066 ms    3.87x
  sort by name, already in order         1.045 ms     0.175 ms    5.97x
  filter box "md" (517 hits)             0.173 ms     0.161 ms    1.07x
  name index "md"                        0.277 ms     0.271 ms    1.02x
  subfolder search "md"                  0.316 ms     0.284 ms    1.11x
  filter box "学习" (13 hits)              0.182 ms     0.155 ms    1.18x
  open/save dialog type "学习"             0.435 ms     0.414 ms    1.05x
  subfolder search "学习"                  0.309 ms     0.266 ms    1.16x
  filter box "*.md" (517 hits)           0.286 ms     0.258 ms    1.11x
  open/save dialog type "*.md"           0.424 ms     0.282 ms    1.50x
  subfolder search "*.md"                0.317 ms     0.285 ms    1.11x
  type-ahead, name not there             0.205 ms     0.166 ms    1.24x
  255 result checks against the original: all the same

TEST DATA VERSIONS
  microsoft/TypeScript 89f33179f436, folder tsc/testdata/baselines/reference/compiler
  torvalds/linux       a79543c10b20
  doocs/leetcode       3b20ff82063d
  imhuay/studies       db56b4ba4e23
