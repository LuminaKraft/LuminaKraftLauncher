fn main() {
    // ZIP LZMA/XZ uses lzma-rust2, so no system liblzma is required.
    tauri_build::build()
}
