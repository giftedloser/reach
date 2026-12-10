# What scripts\package.ps1 builds for Reach's installer.
@{
    name     = "Reach"
    manifest = "apps\reach\app\Cargo.toml"
    crates   = @("-p", "reach")
    exe      = "reach.exe"
}
