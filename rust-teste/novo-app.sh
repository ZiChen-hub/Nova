#!/bin/sh
# cria apps/<pasta>/Cargo.toml: novo-app.sh <pasta> <exe> "<nome>"
mkdir -p apps/$1/src
cat > apps/$1/Cargo.toml <<EOT
[package]
name = "wacos-$1"
version = "0.1.0"
edition = "2021"
description = "$3 (porte em Rust de src/$1)"
publish = false

[[bin]]
name = "$2"
path = "src/main.rs"

[dependencies]
comum = { package = "wacos-comum", path = "../../comum" }
EOT
