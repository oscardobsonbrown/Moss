#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="${1:-aarch64-apple-ios-sim}"
PROFILE="${2:-release}"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-26.0}"

echo "Building moss-mobile-ffi for ${TARGET} (${PROFILE}, iOS ${IPHONEOS_DEPLOYMENT_TARGET})..."
cd "${ROOT_DIR}"

if [ "${PROFILE}" = "release" ]; then
  cargo build -p moss-mobile-ffi --target "${TARGET}" --release
  LIB_SRC="${ROOT_DIR}/target/${TARGET}/release/libmoss_mobile_ffi.a"
else
  cargo build -p moss-mobile-ffi --target "${TARGET}"
  LIB_SRC="${ROOT_DIR}/target/${TARGET}/debug/libmoss_mobile_ffi.a"
fi

OUT_DIR="${ROOT_DIR}/ios/MossMobile/Vendor/MossMobileFFI"
mkdir -p "${OUT_DIR}/lib/${TARGET}" "${OUT_DIR}/include"
cp "${LIB_SRC}" "${OUT_DIR}/lib/${TARGET}/libmoss_mobile_ffi.a"
cp "${ROOT_DIR}/crates/moss-mobile-ffi/include/moss_mobile_ffi.h" "${OUT_DIR}/include/"
cp "${ROOT_DIR}/crates/moss-mobile-ffi/include/module.modulemap" "${OUT_DIR}/include/"

echo "Staged libmoss_mobile_ffi.a -> ${OUT_DIR}/lib/${TARGET}/libmoss_mobile_ffi.a"
