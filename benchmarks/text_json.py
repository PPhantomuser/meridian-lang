import json


def run_workload(n: int) -> int:
    total_len = 0
    for i in range(n):
        cleaned = "  meridian-service  ".strip()
        replaced = cleaned.replace("-", "_")
        payload = json.dumps({"service": replaced, "iter": i}, separators=(",", ":"))
        total_len += len(payload)
    return total_len


if __name__ == "__main__":
    print(run_workload(50000))
