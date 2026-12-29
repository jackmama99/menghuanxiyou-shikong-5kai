"""无极 Rust AI 适配器示例。

从标准输入读取一个观察 JSON，调用 OpenAI 兼容的 HTTP 网关，再只输出一个
受限 AiDecision JSON。没有配置网关时安全返回 fail，不会发送任何游戏输入。
"""

import json
import os
import sys
import urllib.request


def fail(message):
    print(json.dumps({"action": {"kind": "fail", "note": message}, "reason": message, "confidence": 0.0}, ensure_ascii=False))


def extract_json(text):
    text = text.strip()
    if text.startswith("```"):
        text = text.strip("`")
        if text.startswith("json"):
            text = text[4:]
    start = text.find("{")
    end = text.rfind("}")
    if start < 0 or end <= start:
        raise ValueError("模型没有返回 JSON 动作")
    return json.loads(text[start : end + 1])


def main():
    observation = json.load(sys.stdin)
    endpoint = os.environ.get("WUJI30_AI_ENDPOINT", "").strip()
    model = os.environ.get("WUJI30_AI_MODEL", "").strip()
    api_key = os.environ.get("WUJI30_AI_API_KEY", "").strip()
    if not endpoint or not model:
        fail("未配置 WUJI30_AI_ENDPOINT 或 WUJI30_AI_MODEL")
        return
    system = (
        "你是梦幻西游手游时空区的五开任务决策器。只返回一个 JSON 对象，格式为 "
        "{action:{kind:'tap'|'shortcut'|'wait'|'finish'|'fail',...},reason:string,confidence:number}。"
        "tap 只能给 0 到 916、0 到 687 的坐标，wait 不超过 3500 毫秒。"
        "禁止返回命令、脚本、系统路径或多个动作。看不清、状态冲突或需要人工判断时返回 fail。"
    )
    body = json.dumps({"model": model, "temperature": 0, "messages": [
        {"role": "system", "content": system},
        {"role": "user", "content": json.dumps(observation, ensure_ascii=False)},
    ]}, ensure_ascii=False).encode("utf-8")
    request = urllib.request.Request(endpoint, data=body, headers={"Content-Type": "application/json"})
    if api_key:
        request.add_header("Authorization", "Bearer " + api_key)
    try:
        with urllib.request.urlopen(request, timeout=18) as response:
            result = json.loads(response.read().decode("utf-8"))
        content = result["choices"][0]["message"]["content"]
        decision = extract_json(content)
        print(json.dumps(decision, ensure_ascii=False, separators=(",", ":")))
    except Exception as exc:
        fail("AI 网关调用失败：" + type(exc).__name__)


if __name__ == "__main__":
    main()
