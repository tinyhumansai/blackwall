package main

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/gagliardetto/solana-go"
)

// journal is a file in target/ with every transaction but the parts of the upload, written before
// each is sent. It holds nothing secret.
type journal struct{ path string }

func newJournal(o options, p project) journal {
	return journal{filepath.Join(o.repo, "target", "verified", o.cluster+"-"+p.program.String()+".txt")}
}

func (j journal) note(what string, signature solana.Signature) error {
	return j.write(what + ": " + signature.String())
}

func (j journal) cost(lamports int64) error { return j.write("cost: " + sol(lamports)) }

func (j journal) write(line string) error {
	if err := os.MkdirAll(filepath.Dir(j.path), 0o755); err != nil {
		return err
	}
	f, err := os.OpenFile(j.path, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644)
	if err != nil {
		return err
	}
	_, err = fmt.Fprintln(f, time.Now().UTC().Format(time.DateTime), line)
	return errors.Join(err, f.Close())
}

func (j journal) lines() ([]string, error) {
	text, err := os.ReadFile(j.path)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	return strings.Split(strings.TrimSpace(string(text)), "\n"), err
}
