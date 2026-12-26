package main

import (
	"bytes"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// tools puts made-up solana-verify and cargo programs on the PATH. $1 of the first script is
// "build", and it runs in the folder it builds.
func tools(t *testing.T, verify, cargo string) {
	t.Helper()
	dir := t.TempDir()
	for name, script := range map[string]string{"solana-verify": verify, "cargo": cargo, "docker": "exit 0"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte("#!/bin/sh\n"+script+"\n"), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	t.Setenv("PATH", dir+":"+os.Getenv("PATH"))
}

// elf writes a file that starts as a program of this SBPF version.
func elf(version string) string {
	return `[ "$1" = --version ] && echo "solana-verify ` + verifyVersion + `" && exit 0
mkdir -p target/deploy
{ printf '\177ELF\002\001'; head -c 42 /dev/zero; printf '\00` + version + `\000\000\000'; cat program/src/lib.rs; } > target/deploy/staking.so
`
}

func committed(t *testing.T) (repo, commit string) {
	t.Helper()
	repo = folder(t, source())
	for _, args := range [][]string{
		{"-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", "x"},
	} {
		if out, err := exec.Command("git", append([]string{"-C", repo}, args...)...).CombinedOutput(); err != nil {
			t.Fatalf("%s", out)
		}
	}
	commit, err := git(ctx, repo, "rev-parse", "HEAD")
	if err != nil {
		t.Fatal(err)
	}
	return repo, commit
}

func TestTheSameFileTwiceIsKept(t *testing.T) {
	repo, commit := committed(t)
	log := filepath.Join(t.TempDir(), "log")
	tools(t, elf("3")+`echo "$@" >> `+log, "[ -f target/deploy/staking.so ] && echo test >> "+log)
	b := builds{repo: repo, from: repo, commit: commit, out: &bytes.Buffer{}}
	if _, err := b.file(); err == nil {
		t.Error("there is no build yet")
	}
	if err := b.run(ctx); err != nil {
		t.Fatal(err)
	}
	file, err := b.file()
	if err != nil || !bytes.HasPrefix(file, []byte("\x7fELF")) {
		t.Fatal(err)
	}
	did, _ := os.ReadFile(log)
	if n := strings.Count(string(did), "--library-name staking --arch v3"); n != 2 {
		t.Errorf("%d builds: %s", n, did)
	}
	if n := strings.Count(string(did), "test\n"); n != 1 {
		t.Errorf("the tests ran %d times on the file: %s", n, did)
	}
	if err := b.run(ctx); err != nil {
		t.Fatal(err)
	}
	if again, _ := os.ReadFile(log); !bytes.Equal(did, again) {
		t.Error("it built once more")
	}
}

func TestARelativeRepositoryIsBuiltInItsOwnFolder(t *testing.T) {
	repo, commit := committed(t)
	tools(t, elf("3"), "exit 0")
	inside := filepath.Join(repo, "deploy")
	if err := os.MkdirAll(inside, 0o755); err != nil {
		t.Fatal(err)
	}
	t.Chdir(inside)
	if err := (builds{repo: "..", from: repo, commit: commit, out: &bytes.Buffer{}}).run(ctx); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(repo, "target", "verified", commit, "staking.so")); err != nil {
		t.Error(err)
	}
}

func TestABuildThatCannotBeTrustedIsNotKept(t *testing.T) {
	for name, c := range map[string]struct{ verify, cargo, says string }{
		"different each time": {elf("3") + `echo $$ >> target/deploy/staking.so`, "exit 0", "differ"},
		"SBPF v0":             {elf("0"), "exit 0", "SBPF"},
		"failing tests":       {elf("3"), "exit 1", "test"},
		"tests change it":     {elf("3"), "echo x >> target/deploy/staking.so", "changed"},
		"a failing build":     {elf("3") + "exit 1", "exit 0", "solana-verify"},
		"another version":     {`echo "solana-verify 0.1.0"`, "exit 0", "0.1.0"},
	} {
		repo, commit := committed(t)
		tools(t, c.verify, c.cargo)
		b := builds{repo: repo, from: repo, commit: commit, out: &bytes.Buffer{}}
		err := b.run(ctx)
		if err == nil || !strings.Contains(err.Error(), c.says) {
			t.Errorf("%s: %v", name, err)
		}
		if _, err := b.file(); err == nil {
			t.Errorf("%s: the file was kept", name)
		}
	}
}

func TestGitHasToBeCleanAndPublic(t *testing.T) {
	remote := filepath.Join(t.TempDir(), "remote.git")
	repo, commit := committed(t)
	run := func(args ...string) {
		t.Helper()
		if _, err := git(ctx, repo, args...); err != nil {
			t.Fatal(err)
		}
	}
	run("init", "-q", "--bare", remote)
	if err := checkCommit(ctx, repo, remote, commit); err == nil {
		t.Error("it was never pushed")
	}
	run("push", "-q", remote, "HEAD:refs/heads/main")
	if err := checkCommit(ctx, repo, remote, commit); err != nil {
		t.Error(err)
	}
	if err := os.WriteFile(filepath.Join(repo, "README.md"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := checkCommit(ctx, repo, remote, commit); err == nil {
		t.Error("a file is changed")
	}
	run("checkout", "-q", "--", ".")
	if err := os.WriteFile(filepath.Join(repo, "new.txt"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := checkCommit(ctx, repo, remote, commit); err == nil {
		t.Error("a file isn't in git")
	}
}
