//! Core Packaging Factory: emits standalone OS installers (Linux `.tar.gz` +
//! `install.sh` + optional Nix `flake.nix`/`default.nix`, Windows `.cmd`/`.ps1`
//! kit, macOS `.pkg`/`.dmg` staging) **and** a Studio Sync `manifest.json`
//! from a single [`PackagingPlan`].

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive::{TarGzBuilder, sha256_file_hex};
use crate::model::{
    BrandAdapter, FormatArtifact, InstallerError, InstallerManifest, ManifestFormats,
    ManifestPlugin, OsFormatMap, PluginFormat, SigningArtifact, SigningHook, TargetOs,
};

/// Options controlling optional NixOS derivation emission for Linux packages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NixPackagingOptions {
    pub enabled: bool,
    /// Include a `reaperWrapped` / `reaperPackages` helper bundling WebKitGTK 4.1
    /// and GTK3/libsoup3/glib so NixOS REAPER users never wrap REAPER manually.
    pub include_reaper_helper: bool,
    /// Default `WEBKIT_DISABLE_DMABUF_RENDERER` value inside the generated Nix
    /// wrapper (always overridable by user env var via `${VAR:-1}`).
    pub default_disable_dmabuf: bool,
}

impl Default for NixPackagingOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            include_reaper_helper: true,
            default_disable_dmabuf: true,
        }
    }
}

/// One prebuilt plug-in artifact directory or file fed into [`PackagingPlan`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageArtifactInput {
    pub os: TargetOs,
    pub format: PluginFormat,
    /// Path to a built `.vst3` directory, `.clap` file, or staged folder
    /// containing `.clap` + `manifold-editor` + `assets/`.
    pub source_path: PathBuf,
    /// Optional archive filename override (for Studio Sync manifest URLs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// Optional download URL base override (defaults to `{hub_origin}/api/v1/installer/download/...`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
}

/// Single plug-in entry inside a [`PackagingPlan`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagePluginSpec {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub preview_url: String,
    #[serde(default)]
    pub dev_notes: String,
    pub plugin_version: String,
    #[serde(default)]
    pub rev: String,
    pub artifacts: Vec<PackageArtifactInput>,
}

/// Declarative single-source-of-truth packaging plan consumed by [`PackagingFactory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagingPlan {
    pub release_id: String,
    pub shell_version: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub hub_origin: String,
    pub plugins: Vec<PackagePluginSpec>,
    #[serde(default)]
    pub nix: NixPackagingOptions,
}

/// Concrete paths emitted by [`PackagingFactory::emit`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackagingOutputs {
    pub manifest_path: PathBuf,
    pub linux_tarballs: Vec<PathBuf>,
    pub nix_flake_path: Option<PathBuf>,
    pub nix_default_path: Option<PathBuf>,
    pub windows_kits: Vec<PathBuf>,
    pub macos_staging_dirs: Vec<PathBuf>,
    pub signed_artifacts: Vec<PathBuf>,
}

/// Emits standalone OS installers and Studio Sync manifests from one [`PackagingPlan`].
pub struct PackagingFactory<'a> {
    brand: &'a dyn BrandAdapter,
    signer: &'a dyn SigningHook,
}

impl<'a> PackagingFactory<'a> {
    pub fn new(brand: &'a dyn BrandAdapter, signer: &'a dyn SigningHook) -> Self {
        Self { brand, signer }
    }

    pub fn emit(
        &self,
        plan: &PackagingPlan,
        output_dir: &Path,
    ) -> Result<PackagingOutputs, InstallerError> {
        if plan.release_id.trim().is_empty() {
            return Err(InstallerError::InvalidInput(
                "packaging plan release_id cannot be empty".into(),
            ));
        }
        if plan.plugins.is_empty() {
            return Err(InstallerError::InvalidInput(
                "packaging plan must include at least one plugin".into(),
            ));
        }

        fs::create_dir_all(output_dir)?;
        let mut outputs = PackagingOutputs::default();
        let mut manifest_plugins = Vec::with_capacity(plan.plugins.len());
        let mut has_linux_artifacts = false;

        for plugin in &plan.plugins {
            let mut by_os: BTreeMap<String, OsFormatMap> = BTreeMap::new();

            for art in &plugin.artifacts {
                if !art.source_path.exists() {
                    return Err(InstallerError::InvalidInput(format!(
                        "artifact source path does not exist: {}",
                        art.source_path.display()
                    )));
                }

                let (dist_path, artifact_kind) = match art.os {
                    TargetOs::Linux => {
                        has_linux_artifacts = true;
                        let tar_path = self.emit_linux_tarball(plan, plugin, art, output_dir)?;
                        outputs.linux_tarballs.push(tar_path.clone());
                        (tar_path, "linux-tarball")
                    }
                    TargetOs::Windows => {
                        let kit_dir = self.emit_windows_kit(plan, plugin, art, output_dir)?;
                        outputs.windows_kits.push(kit_dir.clone());
                        let manifest_file = kit_dir.join("windows-installer.json");
                        (manifest_file, "windows-kit")
                    }
                    TargetOs::Macos => {
                        let stage_dir = self.emit_macos_staging(plan, plugin, art, output_dir)?;
                        outputs.macos_staging_dirs.push(stage_dir.clone());
                        let build_script = stage_dir.join("build-pkg.sh");
                        (build_script, "macos-pkg-staging")
                    }
                };

                self.signer.sign(&SigningArtifact {
                    os: art.os,
                    kind: artifact_kind.to_owned(),
                    path: dist_path.clone(),
                })?;
                outputs.signed_artifacts.push(dist_path.clone());

                let sha256 = sha256_file_hex(&dist_path)?;
                let size_bytes = fs::metadata(&dist_path)?.len();
                let filename = art.filename.clone().unwrap_or_else(|| {
                    dist_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("payload.bin")
                        .to_owned()
                });
                let download_url = art.download_url.clone().unwrap_or_else(|| {
                    if plan.hub_origin.is_empty() {
                        format!(
                            "/api/v1/installer/download/{}/{}/{}",
                            plugin.slug,
                            art.os.as_str(),
                            art.format.as_str()
                        )
                    } else {
                        format!(
                            "{}/api/v1/installer/download/{}/{}/{}",
                            plan.hub_origin.trim_end_matches('/'),
                            plugin.slug,
                            art.os.as_str(),
                            art.format.as_str()
                        )
                    }
                });

                let entry = by_os.entry(art.os.as_str().to_owned()).or_default();
                let formatted = FormatArtifact {
                    filename,
                    download_url,
                    size_bytes,
                    raw_sha256: sha256,
                    provisioned: false,
                };
                match art.format {
                    PluginFormat::Vst3 => entry.vst3 = Some(formatted),
                    PluginFormat::Clap => entry.clap = Some(formatted),
                }
            }

            manifest_plugins.push(ManifestPlugin {
                slug: plugin.slug.clone(),
                name: plugin.name.clone(),
                group: plugin.group.clone(),
                category: plugin.category.clone(),
                tagline: plugin.tagline.clone(),
                preview_url: plugin.preview_url.clone(),
                dev_notes: plugin.dev_notes.clone(),
                plugin_version: plugin.plugin_version.clone(),
                rev: plugin.rev.clone(),
                badge: format!("v{}", plugin.plugin_version),
                formats: ManifestFormats::ByOs(by_os),
            });
        }

        if has_linux_artifacts && plan.nix.enabled {
            let nix_dir = output_dir.join("nix");
            fs::create_dir_all(&nix_dir)?;
            let flake_path = nix_dir.join("flake.nix");
            let default_path = nix_dir.join("default.nix");
            fs::write(&flake_path, self.render_nix_flake(plan))?;
            fs::write(&default_path, self.render_nix_default(plan))?;
            outputs.nix_flake_path = Some(flake_path);
            outputs.nix_default_path = Some(default_path);
        }

        let hub_origin = if plan.hub_origin.is_empty() {
            self.brand
                .default_hub_origin()
                .unwrap_or_default()
                .to_owned()
        } else {
            plan.hub_origin.clone()
        };
        let theme_url = if hub_origin.is_empty() {
            "/api/v1/installer/theme".to_owned()
        } else {
            format!(
                "{}/api/v1/installer/theme",
                hub_origin.trim_end_matches('/')
            )
        };

        let manifest = InstallerManifest {
            schema_version: 1,
            hub_origin,
            release_id: plan.release_id.clone(),
            shell_version: plan.shell_version.clone(),
            published_at: plan.published_at.clone(),
            os: "all".to_owned(),
            plugins: manifest_plugins,
            egui_theme_spec_url: theme_url,
            ..InstallerManifest::default()
        };

        let manifest_path = output_dir.join("manifest.json");
        let json = serde_json::to_string_pretty(&manifest)
            .map_err(|e| InstallerError::Io(format!("manifest serialize error: {e}")))?;
        fs::write(&manifest_path, json)?;
        outputs.manifest_path = manifest_path;

        Ok(outputs)
    }

    fn emit_linux_tarball(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let linux_dir = output_dir.join("linux");
        fs::create_dir_all(&linux_dir)?;
        let stem = format!(
            "{}-{}-linux-x64-{}",
            plugin.slug,
            plugin.plugin_version,
            art.format.as_str()
        );
        let tar_path = linux_dir.join(format!("{stem}.tar.gz"));
        let file = File::create(&tar_path)?;
        let mut tar = TarGzBuilder::new(file);

        let install_sh = render_linux_install_sh(art.format);
        let install_txt = self.render_linux_install_txt(plan, plugin, art.format);
        tar.append_file(&format!("{stem}/install.sh"), 0o755, install_sh.as_bytes())?;
        tar.append_file(
            &format!("{stem}/INSTALL.txt"),
            0o644,
            install_txt.as_bytes(),
        )?;

        append_path_to_tar(&mut tar, &art.source_path, &stem)?;
        tar.finish()?;
        Ok(tar_path)
    }

    fn emit_windows_kit(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let kit_dir =
            output_dir
                .join("windows")
                .join(format!("{}-{}", plugin.slug, art.format.as_str()));
        fs::create_dir_all(&kit_dir)?;

        let fmt_upper = art.format.upper();
        let cmd_name = format!("Install-{fmt_upper}.cmd");
        let ps1_name = format!("Install-{fmt_upper}.ps1");

        fs::write(kit_dir.join(&cmd_name), render_windows_cmd(art.format))?;
        fs::write(
            kit_dir.join(&ps1_name),
            render_windows_ps1(art.format, self.brand.vendor_name()),
        )?;
        fs::write(
            kit_dir.join("INSTALL.txt"),
            self.render_windows_install_txt(plan, plugin, art.format),
        )?;

        copy_artifact_into(&art.source_path, &kit_dir)?;

        let descriptor = serde_json::json!({
            "schemaVersion": 1,
            "vendor": self.brand.vendor_name(),
            "productLine": self.brand.product_line(),
            "plugin": plugin.name,
            "slug": plugin.slug,
            "version": plugin.plugin_version,
            "shellVersion": plan.shell_version,
            "format": art.format.as_str(),
            "installerEntrypoint": cmd_name,
            "powershellScript": ps1_name,
        });
        fs::write(
            kit_dir.join("windows-installer.json"),
            serde_json::to_string_pretty(&descriptor).unwrap_or_default(),
        )?;
        Ok(kit_dir)
    }

    fn emit_macos_staging(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        art: &PackageArtifactInput,
        output_dir: &Path,
    ) -> Result<PathBuf, InstallerError> {
        let stage_dir =
            output_dir
                .join("macos")
                .join(format!("{}-{}", plugin.slug, art.format.as_str()));
        let payload_root = stage_dir.join("root");
        fs::create_dir_all(&payload_root)?;

        copy_artifact_into(&art.source_path, &payload_root)?;

        let install_location = match art.format {
            PluginFormat::Vst3 => "/Library/Audio/Plug-Ins/VST3",
            PluginFormat::Clap => "/Library/Audio/Plug-Ins/CLAP",
        };
        let identifier = format!(
            "{}.{}.{}",
            self.brand.bundle_identifier_prefix(),
            plugin.slug,
            art.format.as_str()
        );
        let pkg_script = format!(
            "#!/usr/bin/env bash\nset -euo pipefail\nDIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\nOUT=\"${{1:-$DIR/{slug}-{ver}-{fmt}.pkg}}\"\npkgbuild --root \"$DIR/root\" --identifier \"{identifier}\" --version \"{ver}\" --install-location \"{install_location}\" \"$OUT\"\necho \"Built $OUT\"\n",
            slug = plugin.slug,
            ver = plugin.plugin_version,
            fmt = art.format.as_str(),
        );
        let dmg_script = format!(
            "#!/usr/bin/env bash\nset -euo pipefail\nDIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\nOUT=\"${{1:-$DIR/{slug}-{ver}-{fmt}.dmg}}\"\nhdiutil create -volname \"{name}\" -srcfolder \"$DIR/root\" -ov -format UDZO \"$OUT\"\necho \"Built $OUT\"\n",
            slug = plugin.slug,
            ver = plugin.plugin_version,
            fmt = art.format.as_str(),
            name = plugin.name,
        );
        let install_txt = format!(
            "{product} - {name} ({fmt} | macOS)\nVendor: {vendor} | Shell: v{shell}\n\nInstall into ~/Library/Audio/Plug-Ins/{fmt} or run ./build-pkg.sh for system-wide .pkg deployment.\n",
            product = self.brand.product_line(),
            name = plugin.name,
            fmt = art.format.upper(),
            vendor = self.brand.vendor_name(),
            shell = plan.shell_version,
        );

        let pkg_path = stage_dir.join("build-pkg.sh");
        let dmg_path = stage_dir.join("build-dmg.sh");
        fs::write(&pkg_path, pkg_script)?;
        fs::write(&dmg_path, dmg_script)?;
        fs::write(stage_dir.join("INSTALL.txt"), install_txt)?;
        set_executable(&pkg_path);
        set_executable(&dmg_path);
        Ok(stage_dir)
    }

    fn render_linux_install_txt(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        format: PluginFormat,
    ) -> String {
        let dest = match format {
            PluginFormat::Vst3 => "~/.vst3",
            PluginFormat::Clap => "~/.clap",
        };
        let support = self
            .brand
            .support_url()
            .map(|u| format!("Support: {u}\n"))
            .unwrap_or_default();
        format!(
            "{product} - {name} ({fmt} | Linux x64)\n\
             Vendor: {vendor} | Engine Shell: v{shell}\n\
             {support}========================================================================\n\n\
             INSTALL:\n\
               Run ./install.sh (installs into {dest}) and rescan plug-ins in your DAW.\n\n\
             WEBVIEW UI RUNTIME (Linux):\n\
               WebKitGTK 4.1 + GTK3 + libsoup3 + glib:\n\
                 - Arch / Omarchy : webkit2gtk-4.1 gtk3 libsoup3 glib2\n\
                 - Debian / Ubuntu: libwebkit2gtk-4.1-0 libgtk-3-0 libsoup-3.0-0\n\
                 - Fedora         : webkit2gtk4.1 gtk3 libsoup3\n\
               Manifold automatically sets WEBKIT_DISABLE_DMABUF_RENDERER=1 under XWayland\n\
               (override with WEBKIT_DISABLE_DMABUF_RENDERER=0 if desired).\n\n\
             NIXOS:\n\
               See the generated nix/flake.nix and nix/default.nix — bundles webkitgtk_4_1,\n\
               gtk3, libsoup_3, and glib with an overridable WEBKIT_DISABLE_DMABUF_RENDERER\n\
               default so NixOS users do not need to manually wrap REAPER.\n",
            product = self.brand.product_line(),
            name = plugin.name,
            fmt = format.upper(),
            vendor = self.brand.vendor_name(),
            shell = plan.shell_version,
        )
    }

    fn render_windows_install_txt(
        &self,
        plan: &PackagingPlan,
        plugin: &PackagePluginSpec,
        format: PluginFormat,
    ) -> String {
        let dest = match format {
            PluginFormat::Vst3 => r"C:\Program Files\Common Files\VST3",
            PluginFormat::Clap => r"C:\Program Files\Common Files\CLAP",
        };
        let cmd_name = format!("Install-{}.cmd", format.upper());
        [
            format!(
                "{} - {} ({} | Windows x64)",
                self.brand.product_line(),
                plugin.name,
                format.upper()
            ),
            format!(
                "Vendor: {} | Engine Shell: v{}",
                self.brand.vendor_name(),
                plan.shell_version
            ),
            "========================================================================".to_owned(),
            String::new(),
            "FAST INSTALL:".to_owned(),
            "  1. Extract the full archive to a normal folder first.".to_owned(),
            format!("  2. Double-click \"{cmd_name}\" and approve the Administrator prompt."),
            format!("  3. Rescan {} plug-ins in your DAW.", format.upper()),
            String::new(),
            "MANUAL INSTALL:".to_owned(),
            format!("  Copy the plug-in bundle into {dest} and rescan in your DAW."),
            String::new(),
        ]
        .join("\r\n")
    }

    fn render_nix_flake(&self, plan: &PackagingPlan) -> String {
        let dmabuf_default = if plan.nix.default_disable_dmabuf {
            "1"
        } else {
            "0"
        };
        let reaper_block = if plan.nix.include_reaper_helper {
            format!(
                "        reaperPackages = with pkgs; [ pipewire.jack webkitgtk_4_1 gtk3 libsoup_3 glib ];\n\
                 \n\
                 \x20       # Wrapped REAPER helper with WebKitGTK runtime + overridable XWayland DMABUF guard\n\
                 \x20       reaper-wrapped = pkgs.symlinkJoin {{\n\
                 \x20         name = \"reaper-manifold-wrapped\";\n\
                 \x20         nativeBuildInputs = [ pkgs.makeWrapper ];\n\
                 \x20         paths = [ pkgs.reaper ];\n\
                 \x20         postBuild = ''\n\
                 \x20           wrapProgram \"$out/bin/reaper\" \\\n\
                 \x20             --prefix LD_LIBRARY_PATH : \"${{pkgs.lib.makeLibraryPath runtimeLibs}}\" \\\n\
                 \x20             --run 'export WEBKIT_DISABLE_DMABUF_RENDERER=\"${{WEBKIT_DISABLE_DMABUF_RENDERER:-{dmabuf_default}}}\"'\n\
                 \x20         '';\n\
                 \x20       }};\n"
            )
        } else {
            String::new()
        };

        format!(
            "{{ \n\
               description = \"{vendor} {product} (Manifold shell v{shell}) — Linux & NixOS bundle\";\n\
               inputs.nixpkgs.url = \"github:NixOS/nixpkgs/nixos-unstable\";\n\
               outputs = {{ self, nixpkgs }}:\n\
                 let\n\
                   system = \"x86_64-linux\";\n\
                   pkgs = import nixpkgs {{ inherit system; }};\n\
                   runtimeLibs = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];\n\
                 in {{\n\
                   packages.${{system}} = {{\n\
                     default = pkgs.callPackage ./default.nix {{ inherit runtimeLibs; defaultDisableDmabuf = \"{dmabuf_default}\"; }};\n\
             {reaper_block}      }};\n\
                 }};\n\
             }}\n",
            vendor = self.brand.vendor_name(),
            product = self.brand.product_line(),
            shell = plan.shell_version,
        )
    }

    fn render_nix_default(&self, plan: &PackagingPlan) -> String {
        let dmabuf_default = if plan.nix.default_disable_dmabuf {
            "1"
        } else {
            "0"
        };
        format!(
            "{{ pkgs ? import <nixpkgs> {{}}\n\
             , lib ? pkgs.lib\n\
             , runtimeLibs ? with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ]\n\
             , defaultDisableDmabuf ? \"{dmabuf_default}\"\n\
             }}:\n\
             pkgs.stdenvNoCC.mkDerivation {{\n\
               pname = \"manifold-plugins-{rel}\";\n\
               version = \"{shell}\";\n\
               src = ../linux;\n\
               nativeBuildInputs = [ pkgs.makeWrapper ];\n\
               dontBuild = true;\n\
               installPhase = ''\n\
                 mkdir -p \"$out/share/manifold/linux\" \"$out/bin\"\n\
                 cp -a . \"$out/share/manifold/linux/\"\n\
                 cat > \"$out/bin/manifold-runtime-env\" <<'EOF'\n\
                 #!/usr/bin/env bash\n\
                 export LD_LIBRARY_PATH=\"${{LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}}{lib_path}\"\n\
                 export WEBKIT_DISABLE_DMABUF_RENDERER=\"${{WEBKIT_DISABLE_DMABUF_RENDERER:-{dmabuf_default}}}\"\n\
                 exec \"$@\"\n\
                 EOF\n\
                 chmod +x \"$out/bin/manifold-runtime-env\"\n\
               '';\n\
               meta = with lib; {{\n\
                 description = \"{vendor} {product} plug-in distribution with bundled WebKitGTK runtime\";\n\
                 platforms = [ \"x86_64-linux\" ];\n\
               }};\n\
             }}\n",
            rel = sanitize_nix_ident(&plan.release_id),
            shell = plan.shell_version,
            lib_path = "${lib.makeLibraryPath runtimeLibs}",
            vendor = self.brand.vendor_name(),
            product = self.brand.product_line(),
        )
    }
}

fn sanitize_nix_ident(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn render_linux_install_sh(format: PluginFormat) -> String {
    match format {
        PluginFormat::Vst3 => [
            "#!/usr/bin/env bash",
            "set -euo pipefail",
            "SRC=\"$(cd \"$(dirname \"$0\")\" && pwd)\"",
            "DEST=\"$HOME/.vst3\"",
            "mkdir -p \"$DEST\"",
            "for b in \"$SRC\"/*.vst3; do",
            "  [ -d \"$b\" ] || continue",
            "  rm -rf \"$DEST/$(basename \"$b\")\"",
            "  cp -a \"$b\" \"$DEST/\"",
            "  echo \"Installed $(basename \"$b\") -> $DEST\"",
            "done",
            "",
        ]
        .join("\n"),
        PluginFormat::Clap => [
            "#!/usr/bin/env bash",
            "set -euo pipefail",
            "SRC=\"$(cd \"$(dirname \"$0\")\" && pwd)\"",
            "DEST=\"$HOME/.clap\"",
            "mkdir -p \"$DEST\"",
            "for f in \"$SRC\"/*.clap; do",
            "  [ -f \"$f\" ] || continue",
            "  cp -a \"$f\" \"$DEST/\"",
            "  echo \"Installed $(basename \"$f\") -> $DEST\"",
            "done",
            "[ -f \"$SRC/manifold-editor\" ] && cp -a \"$SRC/manifold-editor\" \"$DEST/\"",
            "if [ -d \"$SRC/assets\" ]; then rm -rf \"$DEST/assets\" && cp -a \"$SRC/assets\" \"$DEST/\"; fi",
            "",
        ]
        .join("\n"),
    }
}

fn render_windows_cmd(format: PluginFormat) -> String {
    let fmt_upper = format.upper();
    let ps1 = format!("Install-{fmt_upper}.ps1");
    [
        "@echo off",
        "setlocal",
        &format!("title Manifold {fmt_upper} Installer"),
        &format!("if not exist \"%~dp0{ps1}\" ("),
        &format!("  echo [ERROR] Could not find {ps1}. Extract the full archive first."),
        "  pause",
        "  exit /b 1",
        ")",
        &format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{ps1}\""),
        "set \"RC=%ERRORLEVEL%\"",
        "if not \"%RC%\"==\"0\" pause",
        "exit /b %RC%",
        "",
    ]
    .join("\r\n")
}

fn render_windows_ps1(format: PluginFormat, vendor: &str) -> String {
    let dest = match format {
        PluginFormat::Vst3 => r"C:\Program Files\Common Files\VST3",
        PluginFormat::Clap => r"C:\Program Files\Common Files\CLAP",
    };
    let copy_step = match format {
        PluginFormat::Vst3 => {
            "Get-ChildItem -LiteralPath $SourceDir -Filter '*.vst3' -Directory | ForEach-Object {\r\n\
             \x20 $target = Join-Path $dest $_.Name\r\n\
             \x20 if (Test-Path -LiteralPath $target) { Remove-Item -LiteralPath $target -Recurse -Force }\r\n\
             \x20 Copy-Item -LiteralPath $_.FullName -Destination $target -Recurse -Force\r\n\
             \x20 Write-Host \"Installed $($_.Name) -> $dest\"\r\n\
             }"
        }
        PluginFormat::Clap => {
            "Get-ChildItem -LiteralPath $SourceDir -Filter '*.clap' -File | ForEach-Object {\r\n\
             \x20 Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dest $_.Name) -Force\r\n\
             \x20 Write-Host \"Installed $($_.Name) -> $dest\"\r\n\
             }\r\n\
             $assets = Join-Path $SourceDir 'assets'\r\n\
             if (Test-Path -LiteralPath $assets) {\r\n\
             \x20 $dstAssets = Join-Path $dest 'assets'\r\n\
             \x20 if (Test-Path -LiteralPath $dstAssets) { Remove-Item -LiteralPath $dstAssets -Recurse -Force }\r\n\
             \x20 Copy-Item -LiteralPath $assets -Destination $dstAssets -Recurse -Force\r\n\
             }"
        }
    };
    [
        "param([string]$SourceDir = '')",
        "$ErrorActionPreference = 'Stop'",
        &format!("$dest = '{dest}'"),
        "if ([string]::IsNullOrWhiteSpace($SourceDir)) { $SourceDir = Split-Path -Parent $PSCommandPath }",
        "$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)",
        "if (-not $isAdmin) {",
        "  $cmd = \"& '$($PSCommandPath -replace \"'\",\"''\")' -SourceDir '$($SourceDir -replace \"'\",\"''\")'\"",
        "  $enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd))",
        "  $proc = Start-Process powershell.exe -Verb RunAs -PassThru -Wait -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand',$enc)",
        "  exit $proc.ExitCode",
        "}",
        "New-Item -ItemType Directory -Path $dest -Force | Out-Null",
        &format!("Write-Host 'Installing {vendor} plug-ins into ' $dest"),
        copy_step,
        "",
    ]
    .join("\r\n")
}

fn append_path_to_tar<W: std::io::Write>(
    tar: &mut TarGzBuilder<W>,
    src: &Path,
    prefix: &str,
) -> Result<(), InstallerError> {
    if src.is_file() {
        let name = src
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| InstallerError::InvalidInput("non-UTF-8 artifact filename".into()))?;
        let data = fs::read(src)?;
        let mode = file_posix_mode(src);
        tar.append_file(&format!("{prefix}/{name}"), mode, &data)?;
        return Ok(());
    }
    let root_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| InstallerError::InvalidInput("non-UTF-8 artifact dir name".into()))?;
    let is_plugin_bundle = root_name.ends_with(".vst3");
    let sub_prefix = if is_plugin_bundle {
        format!("{prefix}/{root_name}")
    } else {
        prefix.to_owned()
    };
    append_dir_recursive(tar, src, &sub_prefix)
}

fn append_dir_recursive<W: std::io::Write>(
    tar: &mut TarGzBuilder<W>,
    dir: &Path,
    prefix: &str,
) -> Result<(), InstallerError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let member = format!("{prefix}/{name}");
        if path.is_dir() {
            append_dir_recursive(tar, &path, &member)?;
        } else if path.is_file() {
            let data = fs::read(&path)?;
            let mode = file_posix_mode(&path);
            tar.append_file(&member, mode, &data)?;
        }
    }
    Ok(())
}

fn copy_artifact_into(src: &Path, dest_dir: &Path) -> Result<(), InstallerError> {
    if src.is_file() {
        let name = src
            .file_name()
            .ok_or_else(|| InstallerError::InvalidInput("artifact missing file name".into()))?;
        fs::copy(src, dest_dir.join(name))?;
        return Ok(());
    }
    let root_name = src.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if root_name.ends_with(".vst3") {
        copy_dir_recursive(src, &dest_dir.join(root_name))
    } else {
        copy_dir_recursive(src, dest_dir)
    }
}

pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), InstallerError> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to)?;
            #[cfg(unix)]
            if let Ok(meta) = fs::metadata(&from) {
                let _ = fs::set_permissions(&to, meta.permissions());
            }
        }
    }
    Ok(())
}

fn file_posix_mode(path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            return meta.permissions().mode() & 0o7777;
        }
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if name == "manifold-editor"
        || name.ends_with(".sh")
        || name.ends_with(".so")
        || name.ends_with(".clap")
    {
        0o755
    } else {
        0o644
    }
}

fn set_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}
