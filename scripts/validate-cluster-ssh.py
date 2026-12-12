"""Optional Linux loopback test. Use throwaway keys and a worker-only SSH command."""
import argparse
import getpass
import json
from pathlib import Path
import shlex
import shutil
import socket
import subprocess
import tempfile
import time

ROOT=Path(__file__).resolve().parents[1]


def verify(binary, d):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
    for key in ["host","client"]:
        subprocess.run(["ssh-keygen","-q","-t","ed25519","-N","","-f",d/key],check=True)
    (d/"authorized").write_text("restrict "+(d/"client.pub").read_text())
    server=d/"sshd_config"
    server.write_text(f"""AddressFamily inet
ListenAddress 127.0.0.1
Port {port}
HostKey {d}/host
PidFile {d}/pid
AuthorizedKeysFile {d}/authorized
AllowUsers {getpass.getuser()}
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
DisableForwarding yes
PermitTTY no
ForceCommand {shlex.quote(str(binary))} cluster worker
""")
    config=d/"ssh_config"
    config.write_text(f"""Host local-ntk
  HostName 127.0.0.1
  User {getpass.getuser()}
  Port {port}
  IdentitiesOnly yes
  IdentityFile {d}/client
  UserKnownHostsFile {d}/known
  GlobalKnownHostsFile /dev/null
""")
    known=d/"known"
    known.write_text(f"[127.0.0.1]:{port} "+(d/"host.pub").read_text())
    plan=json.loads((ROOT/"examples/cluster.json").read_text())
    plan.update(workers=[dict(plan["workers"][0],transport={"kind":"ssh","host":"local-ntk"})],attempts=1)
    (d/"plan.json").write_text(json.dumps(plan))
    sshd=shutil.which("sshd") or "/usr/sbin/sshd"
    proc=subprocess.Popen([sshd,"-D","-e","-f",server],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
    try:
        until=time.monotonic()+10
        while not (d/"pid").exists():
            if proc.poll() is not None or time.monotonic()>until:
                raise RuntimeError("local test SSH server failed to start")
            time.sleep(.025)
        def run(name):
            r=subprocess.run([binary,"cluster","run","--plan",d/"plan.json","--workspace",d/name,
                              "--ssh-config",config],capture_output=True,timeout=45)
            return r
        first=run("verified")
        assert first.returncode==0,first.stderr
        assert json.loads(first.stdout)["complete"]
        known.write_text(f"[127.0.0.1]:{port} "+(d/"client.pub").read_text())
        rejected=run("mismatch")
        assert rejected.returncode!=0 and not json.loads(rejected.stdout)["complete"]
        assert not (d/"mismatch/cluster/objects").exists()
        print("Verified SSH loopback execution, key authentication and rejection of an unexpected host key.")
    finally:
        if proc.poll() is None:
            proc.terminate()
        _,log=proc.communicate(timeout=10)
        if proc.returncode or "first" not in locals() or first.returncode:
            print(log.decode(errors="replace"))


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary",type=Path)
    args=parser.parse_args()
    # StrictModes checks ownership up to the user's home. Shared temporary roots are unsuitable.
    with tempfile.TemporaryDirectory(prefix=".ntk-ssh-",dir=Path.home()) as work:
        verify(args.binary.resolve(), Path(work))
