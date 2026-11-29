fn main(){println!("cargo:rerun-if-env-changed=VELORA_MOBILE_ORIGIN");tauri_build::build();}
