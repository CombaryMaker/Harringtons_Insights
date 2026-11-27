// file_help.h - spots the wrong kind of file and tells the person what it is and what to use instead.
// Michael Hugh Harrington, MIT License. Created with the assistance of Claude AI. The formal directing and structure behind
// this work are by Michael Hugh Harrington. Shared, unchanged, by Harrington-3MF and STL-Harrington.
#pragma once
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

namespace fhelp {
enum Tool { TOOL_3MF, TOOL_STLH };
struct Help { std::wstring what, todo; bool empty() const { return what.empty(); } };

static std::wstring lower_ext(const std::wstring& path) {
    size_t s = path.find_last_of(L"\\/"), d = path.find_last_of(L'.');
    if (d == std::wstring::npos || (s != std::wstring::npos && d < s)) return L"";
    std::wstring e = path.substr(d); for (auto& c : e) if (c >= L'A' && c <= L'Z') c = (wchar_t)(c + 32); return e;
}
static bool in(const std::wstring& e, std::initializer_list<const wchar_t*> l) { for (auto x : l) if (e == x) return true; return false; }

static std::wstring needs(Tool t) {
    return t == TOOL_3MF ? L"Harrington-3MF needs STL or OBJ files (the 3D shape files you download or export for printing)."
                         : L"STL-Harrington needs STL or OBJ files to compress, or .stlh files to restore.";
}

// The file's name says it is something this program does not read: what is it, and what should they do instead?
static Help by_name(const std::wstring& path, Tool t) {
    std::wstring e = lower_ext(path); Help h;
    if (e == L".3mf") {
        h.what = L"a 3MF file";
        h.todo = t == TOOL_3MF
            ? L"Harrington-3MF makes new, smaller 3MF files from STL or OBJ files. It does not re-pack a 3MF you already have. Add the STL or OBJ the 3MF was made from, or open the 3MF in your slicer and export the model as STL first."
            : L"STL-Harrington packs STL and OBJ files. Open the 3MF in your slicer and export the model as STL first. (For smaller 3MF files that slicers open, use Harrington-3MF with the STL or OBJ.)";
    } else if (in(e, {L".gcode", L".gco", L".g", L".bgcode", L".gx", L".g3drem", L".makerbot", L".x3g", L".ufp"})) {
        h.what = L"printer instructions (G-code), made by a slicer";
        h.todo = L"This is the sliced print job, not the 3D shape. Add the STL or OBJ model you sliced instead.";
    } else if (in(e, {L".ctb", L".cbddlp", L".photon", L".photons", L".pwmx", L".pwma", L".pwmo", L".pwms", L".pws", L".pw0", L".pwx", L".goo", L".prz", L".jxs", L".sl1", L".sl1s", L".lys", L".lyt", L".chitubox", L".fdg"})) {
        h.what = L"a resin printer's sliced print file (layer pictures)";
        h.todo = L"This is the sliced print job, not the 3D shape. Add the STL or OBJ model you sliced instead.";
    } else if (e == L".stlh") {
        h.what = L"an STL-Harrington compressed file";
        h.todo = L"Restore it to STL with STL-Harrington first, then add the STL here.";
    } else if (in(e, {L".step", L".stp", L".iges", L".igs", L".f3d", L".f3z", L".sldprt", L".sldasm", L".ipt", L".iam", L".x_t", L".x_b", L".sat", L".catpart", L".prt", L".fcstd", L".skp", L".blend", L".scad", L".3dm", L".dwg", L".dxf", L".123dx", L".shapr", L".c4d", L".max", L".ma", L".mb", L".ztl", L".zpr"})) {
        h.what = L"a design (CAD or modelling) file";
        h.todo = L"Open it in the program that made it and export or save the model as STL (or OBJ), then add that file.";
    } else if (in(e, {L".amf", L".ply", L".fbx", L".gltf", L".glb", L".dae", L".3ds", L".x3d", L".wrl", L".vrml", L".usd", L".usdz", L".usdc", L".off", L".3mx"})) {
        h.what = L"a 3D mesh in a format this program does not read";
        h.todo = L"Export or save it as STL or OBJ (Blender, MeshLab or most slicers can do this), then add that file.";
    } else if (e == L".mtl") {
        h.what = L"the colour and material list that goes with an OBJ file";
        h.todo = L"It is not needed here. Add the .obj file itself.";
    } else if (in(e, {L".zip", L".rar", L".7z", L".gz", L".tgz", L".tar", L".bz2", L".xz", L".zst"})) {
        h.what = L"a packed archive (zip)";
        h.todo = L"Unpack it first (right-click it, then Extract All), then add the STL or OBJ files from inside it.";
    } else if (in(e, {L".png", L".jpg", L".jpeg", L".bmp", L".gif", L".webp", L".tif", L".tiff", L".svg", L".heic"})) {
        h.what = L"a picture";
        h.todo = L"Downloads often come with preview pictures. Add only the STL or OBJ files.";
    } else if (in(e, {L".pdf", L".txt", L".md", L".doc", L".docx", L".rtf", L".html", L".htm", L".url"})) {
        h.what = L"a document or web page";
        h.todo = L"Downloads often come with instructions or a licence file. Add only the STL or OBJ files.";
    } else if (in(e, {L".crdownload", L".part", L".download", L".partial", L".tmp"})) {
        h.what = L"a download that has not finished";
        h.todo = L"Let the download finish (or download it again), then add the finished STL or OBJ file.";
    } else if (e == L".lnk") {
        h.what = L"a shortcut";
        h.todo = L"Add the STL or OBJ file itself rather than a shortcut to it.";
    } else {
        h.what = e.empty() ? L"a file with no type ending" : L"a \"" + e + L"\" file";
        h.todo = needs(t);
    }
    return h;
}

static bool starts(const std::vector<uint8_t>& b, const char* s, size_t n) { return b.size() >= n && memcmp(b.data(), s, n) == 0; }
static bool starts_text_ci(const std::vector<uint8_t>& b, size_t skip, const char* s) {   // case-blind, after leading spaces
    size_t i = skip; while (i < b.size() && (b[i] == ' ' || b[i] == '\t' || b[i] == '\r' || b[i] == '\n')) i++;
    for (size_t k = 0; s[k]; k++, i++) { if (i >= b.size()) return false; char c = (char)b[i]; if (c >= 'A' && c <= 'Z') c += 32; if (c != s[k]) return false; }
    return true;
}
static bool looks_like_text(const std::vector<uint8_t>& b) {
    size_t n = b.size() < 4096 ? b.size() : 4096, bad = 0; if (!n) return false;
    for (size_t i = 0; i < n; i++) { uint8_t c = b[i]; if (c == 0 || (c < 9) || (c > 13 && c < 32)) bad++; }
    return bad * 100 < n;   // under 1% control bytes
}
static bool looks_like_gcode(const std::vector<uint8_t>& b) {
    if (!looks_like_text(b)) return false;
    size_t n = b.size() < 16384 ? b.size() : 16384; int lines = 0, g = 0; size_t i = 0;
    while (i < n && lines < 200) {
        size_t j = i; while (j < n && b[j] != '\n') j++;
        size_t k = i; while (k < j && (b[k] == ' ' || b[k] == '\t')) k++;
        if (k < j) {
            lines++; char c = (char)b[k];
            if (c == ';') g++;
            else if ((c == 'G' || c == 'M' || c == 'T') && k + 1 < j && b[k + 1] >= '0' && b[k + 1] <= '9') g++;
        }
        i = j + 1;
    }
    return lines >= 5 && g * 10 >= lines * 8;   // 80% of lines are G/M/T codes or ; comments
}

// The file's name says STL / OBJ / STLH, but what is inside? Returns an empty Help when it is worth trying to read.
// kind: 's' = named .stl, 'o' = named .obj, 'h' = named .stlh
static Help by_content(const std::vector<uint8_t>& b, char kind, Tool t) {
    Help h;
    if (b.empty()) { h.what = L"an empty file (0 bytes)"; h.todo = L"The file has nothing in it. Download or export it again."; return h; }
    if (kind == 's' && b.size() >= 84) { uint32_t n; memcpy(&n, &b[80], 4); if ((uint64_t)84 + 50ull * n == b.size()) return h; }   // a proper binary STL
    if (kind == 'h' && starts(b, "STLH", 4)) return h;
    const wchar_t* named = kind == 's' ? L"STL" : kind == 'o' ? L"OBJ" : L"STLH";
    auto renamed = [&](const wchar_t* real, const std::wstring& todo) { h.what = std::wstring(L"named ") + named + L", but it is really " + real; h.todo = todo; };
    if (starts(b, "PK\x03\x04", 4)) {
        renamed(L"a ZIP package (often a 3MF file or a zipped download)", t == TOOL_3MF
            ? L"If it is a 3MF, Harrington-3MF does not re-pack existing 3MF files; add the STL or OBJ it was made from. If it is a zipped download, rename it to .zip, unpack it and add the STL or OBJ files inside."
            : L"If it is a 3MF, export it as STL from your slicer first. If it is a zipped download, rename it to .zip, unpack it and add the STL or OBJ files inside.");
    } else if (kind != 'h' && starts(b, "STLH", 4)) {
        renamed(L"an STL-Harrington compressed file", L"Rename it to .stlh and restore it with STL-Harrington first.");
    } else if (starts_text_ci(b, 0, "<!doctype html") || starts_text_ci(b, 0, "<html") || starts_text_ci(b, 0, "<head")) {
        renamed(L"a web page", L"The download link gave a web page instead of the model (common when a site needs a sign-in or a button press). Download the model again from the site's own Download button.");
    } else if (starts(b, "%PDF", 4)) { renamed(L"a PDF document", L"Add the real STL or OBJ model file.");
    } else if (starts(b, "\x89PNG", 4) || starts(b, "\xFF\xD8\xFF", 3) || starts(b, "GIF8", 4)) { renamed(L"a picture", L"Add the real STL or OBJ model file.");
    } else if (starts(b, "Rar!", 4) || starts(b, "7z\xBC\xAF", 4) || starts(b, "\x1F\x8B", 2)) {
        renamed(L"a packed archive", L"Unpack it first (with 7-Zip or Windows Extract All), then add the STL or OBJ files inside.");
    } else if (starts_text_ci(b, 0, "ply") && b.size() > 4 && (b[3] == '\n' || b[3] == '\r')) {
        renamed(L"a PLY mesh", L"Save it as STL or OBJ (Blender or MeshLab can do this), then add that file.");
    } else if (starts(b, "glTF", 4)) { renamed(L"a GLB (glTF) mesh", L"Save it as STL or OBJ (Blender can do this), then add that file.");
    } else if (starts_text_ci(b, 0, "iso-10303-21")) { renamed(L"a STEP design file", L"Open it in your CAD program and export it as STL, then add that file.");
    } else if (looks_like_gcode(b)) { renamed(L"printer instructions (G-code)", L"This is a sliced print job, not the 3D shape. Add the STL or OBJ model you sliced instead.");
    } else if (kind == 's' && !looks_like_text(b)) {
        if (b.size() >= 84) { h.what = L"a binary STL whose triangle count does not match its size"; h.todo = L"The file is damaged or was cut short, often by a download that did not finish. Download or export it again."; }
        else { h.what = L"too short to be an STL file"; h.todo = L"The file is damaged or was cut short. Download or export it again."; }
    } else if (kind == 'h') {
        h.what = L"named STLH, but it is not an STL-Harrington file"; h.todo = L"If it is really an STL or OBJ, rename it back to .stl or .obj to compress it.";
    }
    return h;
}

// One line for the Status column.
static std::wstring short_line(const Help& h) { return L"Can't use: " + h.what + L" (details when the run ends)"; }
// The full explanation for a message box.
static std::wstring explain(const std::wstring& name, const Help& h) { return name + L"\r\n    This is " + h.what + L".\r\n    " + h.todo; }
}  // namespace fhelp
