#!/usr/bin/env bash
# 仅操作本次运行的测试对象，生产清单与安装包不参与诊断。
set -euo pipefail
config=$1
key="updates/diagnostics/${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}.bin"
target="${2}$key"
url="${3}/$key"
work=$(mktemp -d "$RUNNER_TEMP/cos-probe.XXXXXXXX")
cd "$work"
cli=("$RUNNER_TEMP/coscli" --config-path "$config" --bucket-type COS)

# COSCLI 的原始报告可能含请求参数。只保留请求阶段、状态、错误码和请求 ID。
report() {
  python3 - "$1" <<'PY'
from pathlib import Path
import re
import sys
from urllib.parse import urlsplit, parse_qs

errors = set()
for path in Path(sys.argv[1]).rglob('*'):
    if not path.is_file() or path.name in {'payload', 'received'}:
        continue
    body = path.read_text(errors='replace')
    for method, url, status, code, request_id in re.findall(
        r'(GET|POST|PUT|DELETE|HEAD) (https?://\S+?): (\d{3}) ([\w.-]*)\(Message: [^\n]*?, RequestId: ([\w-]*)', body
    ):
        query = parse_qs(urlsplit(url).query, keep_blank_values=True)
        operation = method
        if 'uploads' in query:
            operation += ' ?uploads'
        elif 'partNumber' in query:
            operation += ' ?partNumber'
        elif 'uploadId' in query:
            operation += ' ?uploadId'
        errors.add(f'{operation} HTTP {status} {code} request_id={request_id}')
for error in sorted(errors):
    print(error)
if not errors:
    print('COSCLI 未记录可识别的 HTTP 错误码')
PY
}

written=false
cleanup() {
  if [[ "$written" == true ]]; then
    "${cli[@]}" rm "$target" --force > cleanup.log 2>&1 || {
      echo "::warning::无法删除本次测试对象 $key"
      report .
    }
  fi
  rm -rf -- "$work"
}
trap cleanup EXIT

failed=0
for mode in single multipart; do
  mkdir "$mode"
  if [[ "$mode" == single ]]; then
    echo 'zhiji update upload probe' > "$mode/payload"
  else
    head -c 2097153 /dev/urandom > "$mode/payload"
  fi
  echo "Testing $mode upload"
  if ! "${cli[@]}" cp "$mode/payload" "$target" --part-size 1 --thread-num 2 \
    --acl public-read --meta 'Cache-Control:no-store#Content-Type:application/octet-stream' \
    --err-retry-num 0 --fail-output-path "$mode" --process-log-path "$mode" > "$mode/cli.log" 2>&1; then
    report "$mode"
    failed=1
    continue
  fi
  written=true
  curl --fail --silent --show-error --max-time 90 "$url?probe=$mode" -o "$mode/received"
  cmp "$mode/payload" "$mode/received"
  echo "$mode upload and public byte comparison passed"
done
exit "$failed"
