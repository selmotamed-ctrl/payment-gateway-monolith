# shellcheck shell=bash
# Base cloud image cache. Sourced by up.sh; also usable as ./image.sh.

image_path() {
  if [[ -n "${LAB_BASE_IMAGE:-}" ]]; then
    printf '%s' "$LAB_BASE_IMAGE"
  else
    printf '%s/%s' "$LAB_IMAGE_DIR" "$LAB_IMAGE_NAME"
  fi
}

image_sidecar() {
  printf '%s.sha512' "$(image_path)"
}

sha512_of() {
  sha512sum "$1" | awk '{print $1}'
}

sha256_of() {
  sha256sum "$1" | awk '{print $1}'
}

image_verify_against() {
  local file="$1" expected="$2" computed algo
  if [[ "$expected" =~ ^[0-9a-fA-F]{128}$ ]]; then
    algo="sha512"; computed="$(sha512_of "$file")"
  elif [[ "$expected" =~ ^[0-9a-fA-F]{64}$ ]]; then
    algo="sha256"; computed="$(sha256_of "$file")"
  else
    die "image checksum must be 64 (sha256) or 128 (sha512) hex characters"
  fi
  if [[ "${computed,,}" != "${expected,,}" ]]; then
    die "image checksum mismatch for $file: expected ${expected:0:16}… got ${computed:0:16}…"
  fi
  info "verified $(basename "$file") ($algo ${computed:0:16}…)"
}

image_expected_checksum() {
  if [[ -n "${LAB_IMAGE_SHA512:-}" ]]; then
    printf '%s' "$LAB_IMAGE_SHA512"
    return 0
  fi
  if [[ -n "${LAB_IMAGE_SHA256:-}" ]]; then
    printf '%s' "$LAB_IMAGE_SHA256"
    return 0
  fi
  local sums_tmp
  sums_tmp="$(mktemp)"
  info "fetching image checksum list $LAB_IMAGE_SHA512_URL"
  curl -fsSL --retry 3 --connect-timeout 20 -o "$sums_tmp" "$LAB_IMAGE_SHA512_URL" \
    || die "cannot download the image checksum list (set LAB_IMAGE_SHA512 for an offline install)"
  local expected
  expected="$(awk -v f="$LAB_IMAGE_NAME" '$2 == f || $2 == "*" f { print $1; exit }' "$sums_tmp")"
  rm -f "$sums_tmp"
  [[ -n "$expected" ]] || die "no checksum for '$LAB_IMAGE_NAME' in $LAB_IMAGE_SHA512_URL"
  printf '%s' "$expected"
}

image_fetch() {
  ensure_dirs
  require_cmd curl
  require_cmd sha512sum
  require_cmd sha256sum

  local path sidecar expected
  path="$(image_path)"
  path="$(readlink -f "$path" 2>/dev/null || printf '%s' "$path")"
  sidecar="$(image_sidecar)"

  if [[ -n "${LAB_BASE_IMAGE:-}" ]]; then
    [[ -f "$path" ]] || die "LAB_BASE_IMAGE=$path does not exist"
    expected="$(image_expected_checksum)"
    image_verify_against "$path" "$expected"
    printf '%s' "$path"
    return 0
  fi

  if [[ -f "$path" && -f "$sidecar" && -z "${LAB_IMAGE_SHA512:-}" && -z "${LAB_IMAGE_SHA256:-}" ]]; then
    expected="$(cat "$sidecar")"
    image_verify_against "$path" "$expected"
    printf '%s' "$path"
    return 0
  fi

  expected="$(image_expected_checksum)"
  if [[ -f "$path" ]]; then
    image_verify_against "$path" "$expected"
  else
    local part
    part="$path.part"
    info "downloading $LAB_IMAGE_URL"
    curl -fL --retry 3 --connect-timeout 20 --progress-bar -o "$part" "$LAB_IMAGE_URL" \
      || die "image download failed (set LAB_BASE_IMAGE for an offline install)"
    image_verify_against "$part" "$expected"
    mv -f "$part" "$path"
    chmod 0444 "$path"
  fi
  if [[ "$expected" =~ ^[0-9a-fA-F]{128}$ ]]; then
    printf '%s\n' "${expected,,}" >"$sidecar"
  else
    printf '%s\n' "$(sha512_of "$path")" >"$sidecar"
  fi
  chmod 600 "$sidecar"
  info "base image ready: $path ($(du -h "$path" | awk '{print $1}'))"
  printf '%s' "$path"
}

image_cli() {
  local command="${1:-fetch}"
  case "$command" in
    fetch)
      local path
      path="$(image_fetch)"
      printf '%s\n' "$path"
      ;;
    info)
      local path
      path="$(image_path)"
      [[ -f "$path" ]] || die "no cached image at $path; run ./image.sh fetch"
      printf 'path:   %s\n' "$path"
      printf 'size:   %s\n' "$(du -h "$path" | awk '{print $1}')"
      printf 'sha512: %s\n' "$(sha512_of "$path")"
      if [[ -f "$(image_sidecar)" ]]; then
        printf 'pinned: %s\n' "$(cat "$(image_sidecar)")"
      fi
      ;;
    clean)
      rm -f "$LAB_IMAGE_DIR/$LAB_IMAGE_NAME" "$LAB_IMAGE_DIR/$LAB_IMAGE_NAME.sha512" \
        "$LAB_IMAGE_DIR/$LAB_IMAGE_NAME.part"
      info "removed cached base image (VM overlays still reference it; destroy them first)"
      ;;
    *)
      die "usage: ./image.sh fetch|info|clean"
      ;;
  esac
}
