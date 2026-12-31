#!/bin/sh
# Bloxent, by Zrzur. Installs the blx command, the page Bloxent in the admin area, all extensions of the list and the theme Roost.
#   curl -fsSL https://github.com/bloxent/bloxent/releases/latest/download/install.sh | sh
#   curl -fsSL https://github.com/bloxent/bloxent/releases/latest/download/install.sh | sh -s -- --kit starter      only one kit
#   … | sh -s -- --only-tool      no extensions, no theme        … | sh -s -- --no-theme      your panel keeps its look
#   … | sh -s -- --shop      for a shop with Paymenter instead of a panel
#   curl -fsSL https://github.com/bloxent/bloxent/releases/latest/download/install.sh | sh -s -- --remove
set -eu

main() {
    # Everything comes from the releases on GitHub. BLX_BASE is for trying another place.
    BLX_BASE=${BLX_BASE:-${BYP_BASE:-}}
    base=${BLX_BASE:-https://github.com/bloxent/bloxent/releases/latest/download}
    list=${BLX_BASE:+$base/list.json}
    list=${list:-https://raw.githubusercontent.com/bloxent/list/main/extensions.json}
    target=/usr/local/bin/blx
    kit='' panel='' remove='' only='' theme='' shop=''
    while [ $# -gt 0 ]; do
        case $1 in
            --kit) kit=${2:?"--kit needs a name"}; shift ;;
            --panel) panel=${2:?"--panel needs a place"}; shift ;;
            --only-tool) only=--only-tool ;;
            --no-theme) theme=--no-theme ;;
            --shop) shop=yes ;;
            --shop=*) shop=${1#*=} ;;
            --remove) remove=yes ;;
            *) stop "$1 is not known. Use --kit NAME, --only-tool, --no-theme, --panel PLACE, --shop or --remove." ;;
        esac
        shift
    done

    [ "$(uname -s)" = Linux ] || stop "blx runs on the Linux machine your panel is on."
    sudo=''
    if [ "$(id -u)" != 0 ]; then
        command -v sudo >/dev/null 2>&1 || stop "Run this as root."
        sudo=sudo
    fi

    if [ "$remove" ]; then
        # Up to 0.6 it was called byp.
        [ -e "$target" ] || ! ours /usr/local/bin/byp || target=/usr/local/bin/byp
        if [ -x "$target" ] && ! said=$($sudo "$target" remove byteprint --yes --no-color 2>&1 </dev/null); then
            case $said in
                # The section was never there, or the panel is gone.
                *"bloxent is not installed"* | *"byteprint is not installed"* | *"No panel found"*) ;;
                *)
                    say "$said"
                    stop "Bloxent's section could not be taken out of the panel, so blx stays too. When that works, run this again. To delete only the program: ${sudo:+sudo }rm $target"
                    ;;
            esac
        fi
        for link in /usr/bin/blx /usr/bin/byp; do
            case $(readlink "$link" 2>/dev/null) in /usr/local/bin/blx | /usr/local/bin/byp) $sudo rm -f "$link" ;; esac
        done
        [ "$(readlink /usr/local/bin/byp 2>/dev/null)" != blx ] || $sudo rm -f /usr/local/bin/byp
        $sudo rm -f "$target"
        say "blx is gone. Your panel and its extensions stay as they are."
        kept=/var/lib/bloxent; [ ! -d /var/lib/byteprint ] || kept=/var/lib/byteprint
        say "Your restore points are still in $kept."
        return
    fi

    case $base in
        https://* | http://127.0.0.1:*) ;;
        *) stop "The download address must use https." ;;
    esac
    case $(uname -m) in
        x86_64 | amd64) file=blx-linux-x86_64 ;;
        aarch64 | arm64) file=blx-linux-aarch64 ;;
        *) stop "There is no blx for $(uname -m) yet." ;;
    esac

    folder=$(mktemp -d) || stop "There is no room for the download. Is the disk full?"
    trap 'rm -rf "$folder"' EXIT
    trap 'exit 1' INT TERM
    get "$base/$file" "$folder/$file"
    get "$base/SHA256SUMS" "$folder/SHA256SUMS"
    signed "$folder"
    want=$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$folder/SHA256SUMS")
    have=$(sha256sum "$folder/$file" | cut -d' ' -f1)
    if [ -z "$want" ] || [ "$want" != "$have" ]; then
        stop "The download is not the published file. Nothing was installed."
    fi
    # Copied next to the old one first, so blx is never half there.
    if ! { $sudo mkdir -p /usr/local/bin && $sudo cp "$folder/$file" "$target.new" && $sudo chmod 755 "$target.new" && $sudo mv "$target.new" "$target"; }; then
        $sudo rm -f "$target.new"
        stop "blx could not be written to /usr/local/bin. Is the disk full? Nothing was installed."
    fi
    "$target" version >/dev/null 2>&1 || stop "blx is in $target, but this machine does not let it run."
    # Up to 0.6 it was called byp. That name goes on working, unless somebody else's program has it.
    if [ ! -e /usr/local/bin/byp ] || ours /usr/local/bin/byp; then
        $sudo ln -sfn blx /usr/local/bin/byp.link && $sudo mv -f /usr/local/bin/byp.link /usr/local/bin/byp || say "The old name byp could not be linked to blx. Use blx."
    fi
    # Red Hat's sudo does not look into /usr/local/bin.
    if ! $sudo sh -c 'command -v blx' >/dev/null 2>&1 && [ ! -e /usr/bin/blx ]; then
        $sudo ln -s "$target" /usr/bin/blx
    fi

    # For a shop with Paymenter: the page Bloxent in its admin area. A panel beside it is left alone.
    if [ "$shop" ]; then
        set -- shop install bloxent
        [ "$shop" = yes ] || set -- "$@" --shop "$shop"
        [ -z "${BLX_BASE:-}" ] || set -- "$@" --directory "$list"
        $sudo "$target" "$@" || stop "blx is installed. If the shop is somewhere else: ${sudo:+sudo }blx shop install bloxent --shop /path/to/paymenter"
        [ -z "$kit" ] || { shift 3; $sudo "$target" shop kit "$kit" "$@" ${panel:+--panel "$panel"}; }
        say "Open the admin area of your shop: everything else is on the page Bloxent."
        return
    fi
    set -- --directory "$list" --source "$base" --remember
    [ -z "$panel" ] || set -- "$@" --panel "$panel"
    if ! $sudo "$target" info "$@"; then
        say ""
        say "blx is installed. If the panel is somewhere else:"
        say "  ${sudo:+sudo }blx info --panel /path/to/panel --remember"
        return
    fi
    # The first time: its page in the admin area, the extensions and the theme. On a panel that has the page already, only the page is renewed.
    had=''; $sudo "$target" list --json 2>/dev/null </dev/null | grep -q '"id": *"byteprint"' && had=yes
    set -- admin --yes $only $theme
    [ -z "$kit" ] || set -- "$@" --kit "$kit"
    $sudo "$target" "$@" || { say "blx is installed. The rest can be added later: ${sudo:+sudo }blx admin"; [ -z "$kit" ] || return 1; }
    if [ "$kit" ] && [ "$had" ]; then
        $sudo "$target" kit "$kit" --yes
    elif [ "$kit" ]; then
        return
    elif [ -t 1 ] && (: </dev/tty) 2>/dev/null; then
        $sudo "$target" </dev/tty
    else
        say ""
        say "Ready. Start with: ${sudo:+sudo }blx"
    fi
}

# Whether a program is ours, under its old name.
ours() {
    case $("$1" version 2>/dev/null </dev/null) in "byp "[0-9]* | "blx "[0-9]*) return 0 ;; esac
    return 1
}

say() { printf '%s\n' "$1"; }

stop() {
    printf '%s\n' "$1" >&2
    exit 1
}

# Whether the checksums were signed by the makers of blx. The line with the key is filled in for a release that is signed.
key=''
signed() {
    [ "$key" ] || return 0
    command -v openssl >/dev/null 2>&1 || stop "This release is signed, and without openssl the signature cannot be checked. Nothing was installed. Install openssl, then run this again."
    get "$base/SHA256SUMS.sig" "$1/SHA256SUMS.sig"
    { echo "-----BEGIN PUBLIC KEY-----"; printf '%s\n' "$key" | fold -w 64; echo "-----END PUBLIC KEY-----"; } > "$1/key"
    openssl dgst -sha256 -verify "$1/key" -signature "$1/SHA256SUMS.sig" "$1/SHA256SUMS" >/dev/null 2>&1 ||
        stop "The download is not signed by the makers of blx. Nothing was installed."
    head -n 1 "$1/SHA256SUMS" | grep -q '^# byp [0-9]' || stop "The release is not one of blx. Nothing was installed."
}

get() {
    if command -v curl >/dev/null 2>&1; then
        case $1 in https://*) set -- "$1" "$2" --proto '=https' ;; esac
        from=$1 to=$2; shift 2
        curl -fsSL --retry 3 "$@" "$from" -o "$to" || stop "$from could not be downloaded."
    elif command -v wget >/dev/null 2>&1; then
        wget -S -O "$2" "$1" 2>"$2.way" || stop "$1 could not be downloaded. If curl is not installed yet, try it with curl."
        # wget cannot be told to stay on https, so the way it went is looked at before anything is used.
        case $1 in https://*)
            if grep -qi '^ *location: *http:' "$2.way"; then rm -f "$2"; stop "$1 leads to an address without https. Nothing was installed."; fi ;;
        esac
    else
        stop "Please install curl first."
    fi
}

# Called last, so a download that stops half way runs nothing.
main "$@"
