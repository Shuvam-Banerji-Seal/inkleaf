fn main() {
    glib_build_tools::compile_resources(&["resources"], "resources/inkleaf.gresource.xml", "inkleaf.gresource");
}
