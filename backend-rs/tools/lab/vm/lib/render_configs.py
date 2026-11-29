#!/usr/bin/env python3
"""Render runnable lab and pgctl configs for socket or bridge transport.

The committed lab.json/lab.toml describe three VMs at 10.77.0.11-13 with SSH on
port 22 (bridge mode). Socket mode keeps the same private IPs but addresses the
VMs through 127.0.0.11-13 and per-VM SSH ports, which is what QEMU hostfwd can
provide without root.
"""

from __future__ import annotations

import argparse
import copy
import json
import os
import re
import sys

try:  # Python 3.11+
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Arch ships 3.13
    tomllib = None  # type: ignore[assignment]

ROLES = {
    "controller", "app", "edge", "db", "cache", "logs",
    "backup", "object-store", "vault",
}
SECRET_KEY = re.compile(r"(pass(word)?|secret|token|private[-_]?key|credential)", re.I)


def fail(message: str) -> None:
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def find_literal_secrets(value, path="") -> list[str]:
    problems: list[str] = []
    if isinstance(value, list):
        for index, entry in enumerate(value):
            problems.extend(find_literal_secrets(entry, f"{path}[{index}]"))
    elif isinstance(value, dict):
        for key, entry in value.items():
            key_path = f"{path}.{key}" if path else key
            if SECRET_KEY.search(key) and not key.endswith("Env"):
                problems.append(key_path)
            else:
                problems.extend(find_literal_secrets(entry, key_path))
    return problems


def validate_lab(document: dict, source: str) -> None:
    problems: list[str] = []
    if document.get("version") != 1:
        problems.append("version must be 1")
    lab = document.get("lab") or {}
    if not re.fullmatch(r"[a-z][a-z0-9-]{0,40}", lab.get("name", "")):
        problems.append("lab.name is invalid")
    ssh = document.get("ssh") or {}
    if not ssh.get("user"):
        problems.append("ssh.user is required")
    machines = document.get("machines") or []
    if len(machines) < 1:
        problems.append("at least one machine is required")
    ids, addresses, private_ips = set(), set(), set()
    roles: set[str] = set()
    for index, machine in enumerate(machines):
        prefix = f"machines[{index}]"
        machine_id = machine.get("id", "")
        if machine_id in ids:
            problems.append(f"{prefix}.id is duplicated")
        ids.add(machine_id)
        address = machine.get("address", "")
        if address in addresses:
            problems.append(f"{prefix}.address is duplicated")
        addresses.add(address)
        private_ip = machine.get("privateIp", address)
        if private_ip in private_ips:
            problems.append(f"{prefix}.privateIp is duplicated")
        private_ips.add(private_ip)
        machine_roles = set(machine.get("roles") or [])
        unknown = machine_roles - ROLES
        if unknown:
            problems.append(f"{prefix}.roles has unknown roles: {sorted(unknown)}")
        if not machine_roles:
            problems.append(f"{prefix}.roles must not be empty")
        roles |= machine_roles
    for required in ("app", "db", "cache", "logs", "backup"):
        if required not in roles:
            problems.append(f"at least one machine needs role '{required}'")
    services = document.get("services") or {}
    store = services.get("objectStore")
    if not store:
        problems.append("services.objectStore is required by the matrix schema")
    else:
        machine = next((m for m in machines if m.get("id") == store.get("machine")), None)
        if machine is None or "object-store" not in machine.get("roles", []):
            problems.append("services.objectStore.machine must carry role object-store")
        if store.get("provision") is False and not (store.get("accessKeyEnv") and store.get("secretKeyEnv")):
            problems.append("services.objectStore.provision=false needs accessKeyEnv and secretKeyEnv")
    vault = services.get("vault")
    if vault:
        machine = next((m for m in machines if m.get("id") == vault.get("machine")), None)
        if machine is None or "vault" not in machine.get("roles", []):
            problems.append("services.vault.machine must carry role vault")
    for problem in find_literal_secrets(document):
        problems.append(f"literal secret is not allowed at {problem}")
    if problems:
        fail(f"invalid {source}:\n  - " + "\n  - ".join(problems))


def validate_pgctl(document: dict, source: str) -> None:
    problems: list[str] = []
    if document.get("version") != 1:
        problems.append("version must be 1")
    hosts = document.get("hosts") or []
    if not hosts:
        problems.append("at least one host is required")
    names = set()
    for index, host in enumerate(hosts):
        prefix = f"hosts[{index}]"
        name = host.get("name")
        if not name:
            problems.append(f"{prefix}.name is required")
        elif name in names:
            problems.append(f"{prefix}.name is duplicated")
        names.add(name)
        if not host.get("address"):
            problems.append(f"{prefix}.address is required")
        if not host.get("roles"):
            problems.append(f"{prefix}.roles must not be empty")
    deployment = document.get("deployment") or {}
    if deployment.get("environment") not in {"production", "staging", "development", "test"}:
        problems.append("deployment.environment is invalid")
    if problems:
        fail(f"invalid {source}:\n  - " + "\n  - ".join(problems))


def render_lab(document: dict, mode: str, ssh_key: str, port_base: int, schema_path: str) -> dict:
    rendered = copy.deepcopy(document)
    rendered["$schema"] = schema_path
    rendered["ssh"]["keyPath"] = ssh_key
    rendered["ssh"]["generateKeyIfMissing"] = False
    for index, machine in enumerate(rendered["machines"]):
        if mode == "socket":
            machine["address"] = f"127.0.0.{11 + index}"
            machine["sshPort"] = port_base + index
        else:
            machine["sshPort"] = 22
        machine.setdefault("privateIp", machine.get("address"))
    return rendered


def rewrite_hosts(text: str, mode: str, ssh_key: str, port_base: int) -> str:
    lines = text.splitlines()
    output: list[str] = []
    block: list[str] = []

    def emit(host_block: list[str]) -> None:
        if not host_block:
            return
        name = ""
        for line in host_block:
            match = re.match(r'\s*name\s*=\s*"([^"]+)"', line)
            if match:
                name = match.group(1)
                break
        index = 0
        if name == "pg-lab-core":
            index = 1
        elif name == "pg-lab-backup":
            index = 2
        address = f"127.0.0.{11 + index}" if mode == "socket" else f"10.77.0.{11 + index}"
        port = str(port_base + index) if mode == "socket" else "22"
        saw_address = saw_port = saw_key = False
        for line in host_block:
            if re.match(r"\s*address\s*=", line):
                line = f'address = "{address}"'
                saw_address = True
            elif re.match(r"\s*ssh_port\s*=", line):
                line = f"ssh_port = {port}"
                saw_port = True
            elif re.match(r"\s*ssh_key\s*=", line):
                line = f'ssh_key = "{ssh_key}"'
                saw_key = True
            output.append(line)
        if not saw_address:
            output.append(f'address = "{address}"')
        if not saw_port:
            output.append(f"ssh_port = {port}")
        if not saw_key:
            output.append(f'ssh_key = "{ssh_key}"')

    for line in lines:
        if line.strip() == "[[hosts]]":
            emit(block)
            block = [line]
        elif block and line.startswith("[") and line.strip() != "":
            emit(block)
            block = []
            output.append(line)
        elif block:
            block.append(line)
        else:
            output.append(line)
    emit(block)
    return "\n".join(output) + "\n"


def ssh_config(document: dict, mode: str, key: str, known_hosts: str, port_base: int) -> str:
    lines = [
        "# Generated by tools/lab/vm/render-configs.sh. Mode 0600.",
        "# Usage: ssh -F this-file pg-lab-core",
        "",
    ]
    for index, machine in enumerate(document["machines"]):
        name = machine["id"]
        short = name.removeprefix("pg-lab-")
        host_name = f"127.0.0.{11 + index}" if mode == "socket" else machine.get("privateIp", machine["address"])
        port = str(port_base + index) if mode == "socket" else "22"
        lines += [
            f"Host {name} {short}",
            f"  HostName {host_name}",
            f"  Port {port}",
            "  User lab",
            f"  IdentityFile {key}",
            "  IdentitiesOnly yes",
            "  StrictHostKeyChecking accept-new",
            f"  UserKnownHostsFile {known_hosts}",
            "  ServerAliveInterval 15",
            "  ServerAliveCountMax 3",
            "  LogLevel ERROR",
            "",
        ]
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--lab", required=True)
    parser.add_argument("--pgctl", required=True)
    parser.add_argument("--mode", choices=["socket", "bridge"], required=True)
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("--ssh-key", required=True)
    parser.add_argument("--known-hosts", required=True)
    parser.add_argument("--port-base", type=int, default=22011)
    parser.add_argument("--schema", required=True)
    args = parser.parse_args(argv[1:])

    with open(args.lab, encoding="utf-8") as handle:
        lab_text = handle.read()
    try:
        lab = json.loads(lab_text)
    except json.JSONDecodeError as error:
        fail(f"{args.lab} is not valid JSON: {error}")
    validate_lab(lab, args.lab)

    rendered = render_lab(lab, args.mode, args.ssh_key, args.port_base, args.schema)
    validate_lab(rendered, f"rendered {args.mode} lab")

    os.makedirs(args.out_dir, exist_ok=True)
    lab_out = os.path.join(args.out_dir, f"lab.{args.mode}.json")
    with open(lab_out, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(rendered, handle, indent=2)
        handle.write("\n")
    os.chmod(lab_out, 0o600)

    with open(args.pgctl, encoding="utf-8") as handle:
        pgctl_text = handle.read()
    rendered_toml = rewrite_hosts(pgctl_text, args.mode, args.ssh_key, args.port_base)
    if args.mode == "socket":
        # Host-forwarded traffic reaches the guests from QEMU's slirp gateway.
        rendered_toml = rendered_toml.replace(
            'lan_allowlist = ["10.77.0.0/24", "127.0.0.1/32", "::1/128"]',
            'lan_allowlist = ["10.77.0.0/24", "10.0.2.0/24", "127.0.0.1/32", "::1/128"]',
        )
    pgctl_out = os.path.join(args.out_dir, f"pgctl.{args.mode}.toml")
    with open(pgctl_out, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(rendered_toml)
    os.chmod(pgctl_out, 0o600)

    if tomllib is not None:
        try:
            parsed = tomllib.loads(rendered_toml)
        except tomllib.TOMLDecodeError as error:
            fail(f"rendered pgctl TOML is invalid: {error}")
        validate_pgctl(parsed, pgctl_out)

    ssh_dir = os.path.dirname(args.known_hosts)
    os.makedirs(ssh_dir, exist_ok=True)
    ssh_path = os.path.join(ssh_dir, "config")
    with open(ssh_path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(ssh_config(rendered, args.mode, args.ssh_key, args.known_hosts, args.port_base))
    os.chmod(ssh_path, 0o600)

    env_path = os.path.join(args.out_dir, "env.sh")
    with open(env_path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(
            "# Generated by render-configs.sh. Source it in the coordinator shell.\n"
            f"export LAB_MATRIX_CONFIG='{lab_out}'\n"
            f"export LAB_PGCTL_CONFIG='{pgctl_out}'\n"
            f"export LAB_SSH_CONFIG='{ssh_path}'\n"
            f"export LAB_TRANSPORT='{args.mode}'\n"
            f"export LAB_VM_DIR='{os.path.dirname(os.path.abspath(args.lab))}'\n"
        )
    os.chmod(env_path, 0o600)

    print(f"lab config:    {lab_out}")
    print(f"pgctl config:  {pgctl_out}")
    print(f"ssh config:    {ssh_path}")
    print(f"environment:   {env_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
