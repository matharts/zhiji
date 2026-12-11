# 参数只经 argv 传递。应用目录由调用方固定为 /Applications，普通用户只读事务状态。
set -eu
umask 077
cd -P "$1"
shift
archive=$1
digest=$2
version=$3
original=$4
token=$5
signals=$6
case "$token" in ''|*[!0-9a-f]*) exit 1;; esac
test "${#token}" = 32
target="./知几.app"
# /private/var/tmp 在 macOS 的 Data 卷上，sticky 位防止普通用户调换 root 事务目录。
trusted_tmp=/private/var/tmp
test "$(/usr/bin/stat -f '%u:%p' "$trusted_tmp")" = "0:41777"
test "$(/usr/bin/stat -f '%d' "$trusted_tmp")" = "$(/usr/bin/stat -f '%d' .)"
tx="$trusted_tmp/.zhiji-update-$token"
private="$tx/private"
new="$private/知几.app"
exe="Contents/MacOS/zhiji"
identity() { /usr/bin/printf '%s:%s\n' "$(/usr/bin/stat -f '%d:%i' "$1")" "$(/usr/bin/stat -f '%d:%i' "$1/$exe")"; }
swap() {
    /usr/bin/osascript -l JavaScript -e 'ObjC.bindFunction("renamex_np", ["int", ["char *","char *","unsigned int"]]); function run(a) { if ($.renamex_np(a[0],a[1],2) !== 0) throw Error("swap"); }' -- "$1" "$2"
}
# 使用普通安装器的同一把内核锁。父 shell 持有文件描述符到事务结束，异常退出时由内核释放。
lock=./.zhiji-update.lock
if test ! -e "$lock"; then (set -C; umask 022; : > "$lock") || true; fi
test ! -L "$lock"
test -f "$lock"
exec 9<"$lock"
/usr/bin/osascript -l JavaScript -e 'ObjC.bindFunction("flock", ["int",["int","int"]]); if ($.flock(9,6) !== 0) throw Error("locked");'
test ! -L "$target"
test "$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$target/Contents/Info.plist")" = "com.matharts.zhiji"
test "$(identity "$target")" = "$original"
/bin/mkdir "$tx"
trap '/bin/rm -rf "$tx"' EXIT
/bin/mkdir "$private"
# 只复制有界的归档字节到 root 私有目录。解包器只接触与原签名包一致的副本。
/bin/dd if="$archive" of="$private/release" bs=1048576 count=257 2>/dev/null
actual=$(/usr/bin/shasum -a 256 "$private/release")
test "${actual%% *}" = "$digest"
/usr/bin/tar --no-same-owner --no-same-permissions --no-acls --no-xattrs --no-fflags --no-mac-metadata -xzf "$private/release" -C "$private"
/usr/bin/find "$new" -type d -exec /bin/chmod 755 {} +
/usr/bin/find "$new" -type f -perm -100 -exec /bin/chmod 755 {} +
/usr/bin/find "$new" -type f ! -perm -100 -exec /bin/chmod 644 {} +
/usr/bin/codesign --verify --deep --strict "$new"
/usr/bin/codesign --verify --deep --strict "$target"
team() { /usr/bin/codesign -dvvv "$1" 2>&1 | /usr/bin/sed -n 's/^TeamIdentifier=//p'; }
old_team=$(team "$target")
test -n "$old_team"
test "$old_team" = "$(team "$new")"
test "$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$new/Contents/Info.plist")" = "com.matharts.zhiji"
test "$(/usr/bin/plutil -extract CFBundleShortVersionString raw -o - "$new/Contents/Info.plist")" = "$version"
test "$(identity "$target")" = "$original"
replacement=$(identity "$new")
swap "$new" "$target"
# 此后保留原件，直至用户进程确认成功启动或安全换回。
trap - EXIT
/bin/chmod 711 "$tx"
/usr/bin/printf '%s\n' "$replacement" > "$tx/swapped"
/bin/chmod 444 "$tx/swapped"
i=0
while test "$i" -lt 120; do
    if test -f "$signals/started"; then
        /bin/rm -rf "$tx" || :
        exit 0
    fi
    test ! -f "$signals/failed" || break
    /bin/sleep 0.5
    i=$((i+1))
done
if test "$(identity "$target")" = "$replacement" && swap "$new" "$target"; then
    /bin/rm -rf "$tx"
    exit 2
fi
# 保留旧应用，并将其位置返回给用户。
exit 3
