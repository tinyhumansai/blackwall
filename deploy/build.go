package main

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
)

const (
	// verifyVersion is the solana-verify that OtterSec's server builds with too.
	verifyVersion = "0.6.2"
	// sbpf is the only version of program files that mainnet still takes.
	sbpf = 3
)

// verifyArgs is how solana-verify has to build this repository. They also go into the public
// record, and without --arch it builds v0.
var verifyArgs = []string{"--library-name", "staking", "--arch", "v3"}

// builds makes the program file of one commit in Solana's official Docker image.
type builds struct {
	// repo is this repository, and from is where a clean copy comes from: the public address.
	repo, from, commit string
	out                io.Writer
}

func (b builds) folder() string { return filepath.Join(b.repo, "target", "verified", b.commit) }

// file is the program that run made. It is only there if every check passed.
func (b builds) file() ([]byte, error) {
	file, err := os.ReadFile(filepath.Join(b.folder(), "staking.so"))
	if errors.Is(err, os.ErrNotExist) {
		return nil, fmt.Errorf("there is no verified build of %s: run the build step", b.commit)
	}
	return file, err
}

// run builds the commit twice from separate clean copies, compares them, and runs the program's
// tests against the file.
func (b builds) run(ctx context.Context) error {
	if file, err := b.file(); err == nil {
		fmt.Fprintf(b.out, "  built already: %d bytes, hash %s\n", len(file), codeHash(file))
		return nil
	}
	// Its commands run in different folders, where a relative path means something else.
	repo, err := filepath.Abs(b.repo)
	if err != nil {
		return err
	}
	b.repo = repo
	version, err := b.command(ctx, "", io.Discard, "solana-verify", "--version")
	if err != nil {
		return fmt.Errorf("solana-verify: %w", err)
	}
	if !slices.Contains(strings.Fields(version), verifyVersion) {
		return fmt.Errorf("this needs solana-verify %s, not %s", verifyVersion, version)
	}
	var first []byte
	for _, name := range []string{"first", "second"} {
		file, err := b.build(ctx, name)
		if err != nil {
			return err
		}
		fmt.Fprintf(b.out, "  the %s build: %d bytes, hash %s\n", name, len(file), codeHash(file))
		if first != nil && !bytes.Equal(first, file) {
			return errors.New("the two builds differ, so nobody could verify this program")
		}
		first = file
	}
	if v, err := programVersion(first); err != nil || v != sbpf {
		return fmt.Errorf("the program is SBPF v%d and mainnet takes v%d only (%v)", v, sbpf, err)
	}
	fmt.Fprintln(b.out, "  running the program's tests against this file")
	copied := filepath.Join(b.folder(), "second")
	if err := b.logged(ctx, copied, "tests", "cargo", "test", "--locked"); err != nil {
		return err
	}
	if after, err := os.ReadFile(built(copied)); err != nil || !bytes.Equal(after, first) {
		return errors.New("the file changed during its tests")
	}
	// Under its name only once it is complete.
	part := filepath.Join(b.folder(), "part")
	if err := os.WriteFile(part, first, 0o644); err != nil {
		return err
	}
	return os.Rename(part, filepath.Join(b.folder(), "staking.so"))
}

func built(dir string) string { return filepath.Join(dir, "target", "deploy", "staking.so") }

func (b builds) build(ctx context.Context, name string) ([]byte, error) {
	dir := filepath.Join(b.folder(), name)
	if err := os.RemoveAll(dir); err != nil {
		return nil, err
	}
	if err := os.MkdirAll(b.folder(), 0o755); err != nil {
		return nil, err
	}
	if _, err := git(ctx, b.repo, "clone", "--quiet", "--no-checkout", b.from, dir); err != nil {
		return nil, err
	}
	if _, err := git(ctx, dir, "checkout", "--quiet", b.commit); err != nil {
		return nil, err
	}
	args := append([]string{"build", dir}, verifyArgs...)
	if err := b.logged(ctx, dir, name, "solana-verify", args...); err != nil {
		return nil, err
	}
	return os.ReadFile(built(dir))
}

// logged runs a command and keeps what it says in a file.
func (b builds) logged(ctx context.Context, dir, name, command string, args ...string) error {
	path := filepath.Join(b.folder(), name+".log")
	log, err := os.Create(path)
	if err != nil {
		return err
	}
	defer log.Close()
	fmt.Fprintf(b.out, "  %s %s, see %s\n", command, args[0], path)
	if _, err := b.command(ctx, dir, log, command, args...); err != nil {
		return fmt.Errorf("%s %s failed: %w. See %s", command, args[0], err, path)
	}
	return nil
}

func (b builds) command(ctx context.Context, dir string, log io.Writer, name string, args ...string) (string, error) {
	cmd := exec.CommandContext(ctx, name, args...)
	cmd.Dir = dir
	// With this set, cargo would leave the file somewhere else, or test another one.
	cmd.Env = slices.DeleteFunc(os.Environ(), func(v string) bool { return strings.HasPrefix(v, "CARGO_TARGET_DIR=") })
	var out bytes.Buffer
	cmd.Stdout, cmd.Stderr = io.MultiWriter(&out, log), log
	err := cmd.Run()
	return strings.TrimSpace(out.String()), err
}

// git runs git without the person's own settings and passwords, so that what works here works for
// everyone.
func git(ctx context.Context, dir string, args ...string) (string, error) {
	out, err := gitBytes(ctx, dir, args...)
	return strings.TrimSpace(string(out)), err
}

func gitBytes(ctx context.Context, dir string, args ...string) ([]byte, error) {
	cmd := exec.CommandContext(ctx, "git", append([]string{"-C", dir}, args...)...)
	cmd.Env = append(os.Environ(), "GIT_CONFIG_GLOBAL=/dev/null", "GIT_CONFIG_SYSTEM=/dev/null", "GIT_TERMINAL_PROMPT=0")
	var said bytes.Buffer
	cmd.Stderr = &said
	out, err := cmd.Output()
	if err != nil {
		return nil, fmt.Errorf("git %s: %w: %s", args[0], err, strings.TrimSpace(said.String()))
	}
	return out, nil
}

// checkCommit makes sure that anyone can get exactly what is deployed: nothing here differs from
// the commit, and it is part of a branch at the public address.
func checkCommit(ctx context.Context, repo, remote, commit string) error {
	changed, err := git(ctx, repo, "status", "--porcelain")
	if err != nil {
		return err
	}
	if changed != "" {
		return fmt.Errorf("these files aren't committed:\n%s", changed)
	}
	heads, err := git(ctx, repo, "ls-remote", "--heads", remote)
	if err != nil {
		return err
	}
	for line := range strings.Lines(heads) {
		tip, _, _ := strings.Cut(line, "\t")
		// A tip that isn't here is an error too, and then another branch may have it.
		if _, err := git(ctx, repo, "merge-base", "--is-ancestor", commit, tip); err == nil {
			return nil
		}
	}
	return fmt.Errorf("no branch of %s has %s: push it, or fetch if someone pushed after it", remote, commit)
}
