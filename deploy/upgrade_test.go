package main

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gagliardetto/solana-go"
)

// newer is a stage whose program is live, and whose repository has a newer and longer one.
func newer(t *testing.T, resizes bool) (*stage, []byte) {
	t.Helper()
	s := newStage(t)
	for _, step := range []string{"deploy", "initialize", "publish"} {
		if err := s.run(step, "-send"); err != nil {
			t.Fatal(err)
		}
	}
	if resizes {
		s.fake.accounts[elfLength] = &fakeAccount{1, solana.MustPublicKeyFromBase58("Feature111111111111111111111111111111111111"), make([]byte, 9)}
		s.fake.accounts[elfLength].data[0] = 1
	}
	s.answers["/api/ram"] = &answer{200, "application/json", "", `{"moves":false}`}
	return s, s.commit(s.made(9000, true))
}

// commit adds a commit to the repository, with this as its verified build.
func (s *stage) commit(file []byte) []byte {
	s.t.Helper()
	repo := s.flags["repo"]
	idl := filepath.Join(repo, "idl", "staking.json")
	text, err := os.ReadFile(idl)
	if err != nil {
		s.t.Fatal(err)
	}
	if err := os.WriteFile(idl, append(text, '\n'), 0o644); err != nil {
		s.t.Fatal(err)
	}
	if _, err := git(ctx, repo, "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qam", "newer"); err != nil {
		s.t.Fatal(err)
	}
	commit, _ := git(ctx, repo, "rev-parse", "HEAD")
	path := filepath.Join(repo, "target", "verified", commit, "staking.so")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		s.t.Fatal(err)
	}
	if err := os.WriteFile(path, file, 0o644); err != nil {
		s.t.Fatal(err)
	}
	s.flags["hash"] = codeHash(file)
	return file
}

func (s *stage) code() *fakeAccount {
	code, _ := codeAddress(s.program)
	return s.fake.accounts[code]
}

func (s *stage) sol() uint64 { return s.fake.accounts[s.authority].lamports }

func (s *stage) buffer(file []byte) *fakeAccount {
	buffer, _ := bufferAddress(s.authority, file)
	return s.fake.accounts[buffer]
}

func TestAnUpgrade(t *testing.T) {
	for name, resizes := range map[string]bool{"the loader resizes": true, "the tool extends": false} {
		s, file := newer(t, resizes)
		sent, before, old := len(s.fake.sent), s.sol(), s.code().lamports
		if err := s.run("upgrade"); err != nil || len(s.fake.sent) != sent || !strings.Contains(s.out.String(), "nothing was sent") {
			t.Fatalf("%s: a dry run: %v, %d sent\n%s", name, err, len(s.fake.sent)-sent, &s.out)
		}
		size := codeHeader + len(file)
		if !resizes {
			size = codeHeader + 3000 + 10_240
		}
		stays := rent(uint64(size)) - old
		back := rent(uint64(bufferHeader + len(file)))
		if resizes {
			back -= stays
		}
		for _, want := range []string{
			codeHash(s.made(3000, false)), codeHash(file),
			sol(int64(rent(uint64(bufferHeader + len(file))))), "stays: " + sol(int64(stays)), "gives " + sol(int64(back)),
		} {
			if !strings.Contains(s.out.String(), want) {
				t.Errorf("%s: it doesn't say %q:\n%s", name, want, &s.out)
			}
		}
		typed := s.typed
		s.typed = "yes\n"
		if err := s.run("upgrade", "-send"); err == nil || len(s.fake.sent) != sent {
			t.Fatalf("%s: went on without the address: %v", name, err)
		}
		s.typed = typed
		if err := s.run("upgrade", "-send"); err != nil {
			t.Fatalf("%s: %v\n%s", name, err, &s.out)
		}
		code := s.code().data
		if len(code) != size || !bytes.Equal(code[codeHeader:codeHeader+len(file)], file) {
			t.Errorf("%s: %d bytes of code", name, len(code))
		}
		if s.buffer(file) != nil || s.sol() != before-stays {
			t.Errorf("%s: it cost %d, and %d is in the code", name, before-s.sol(), stays)
		}
		// A program can't be called in the slot it was deployed in.
		if s.fake.slot < binary.LittleEndian.Uint64(code[4:])+2 {
			t.Errorf("%s: it ended in slot %d", name, s.fake.slot)
		}
		if !strings.Contains(s.out.String(), "never put back") {
			t.Errorf("%s: it doesn't say what comes next:\n%s", name, &s.out)
		}
		for _, step := range []string{"upgrade", "publish", "publish", "summary"} {
			if err := s.run(step, "-send"); err != nil {
				t.Errorf("%s: %s: %v", name, step, err)
			}
		}
		if s.sol() < before-stays-rent(400) {
			t.Errorf("%s: publishing kept %d", name, before-stays-s.sol())
		}
	}
}

// Whatever happens in between, the next run ends with the same program and the same SOL.
func TestAnUpgradeGoesOnAfterItStopped(t *testing.T) {
	for stop := range 26 {
		t.Run(fmt.Sprint(stop), func(t *testing.T) {
			t.Parallel()
			s, file := newer(t, stop%2 == 0)
			before, old, sent := s.sol(), s.code().lamports, len(s.fake.sent)
			s.fake.answer = func(n int) int {
				if n > sent+stop/2 {
					return 403
				}
				return 0
			}
			err := s.run("upgrade", "-send")
			s.fake.answer = nil
			if again := s.run("upgrade", "-send"); again != nil {
				t.Fatalf("%v, and then %v", err, again)
			}
			if got := s.code().data[codeHeader:][:len(file)]; !bytes.Equal(got, file) || s.buffer(file) != nil {
				t.Error("the code differs")
			}
			if s.sol()+s.code().lamports != before+old {
				t.Errorf("%d is lost", before+old-s.sol()-s.code().lamports)
			}
		})
	}
}

func TestAnUnfinishedUpgradeGivesItsSOLBack(t *testing.T) {
	s, file := newer(t, true)
	before, sent := s.sol(), len(s.fake.sent)
	s.fake.answer = func(n int) int {
		if n > sent+4 {
			return 403
		}
		return 0
	}
	if err := s.run("upgrade", "-send"); err == nil || s.buffer(file) == nil {
		t.Fatalf("%v", err)
	}
	s.fake.answer = nil
	// The buffer is found although the repository is at another commit by now.
	s.commit(s.made(200, true))
	sent = len(s.fake.sent)
	if err := s.run("refund"); err != nil || len(s.fake.sent) != sent || !strings.Contains(s.out.String(), sol(int64(s.buffer(file).lamports))) {
		t.Fatalf("a dry run: %v\n%s", err, &s.out)
	}
	if err := s.run("refund", "-send"); err != nil || s.buffer(file) != nil || s.sol() != before {
		t.Errorf("%v, %d is missing\n%s", err, before-s.sol(), &s.out)
	}
	sent = len(s.fake.sent)
	if err := s.run("refund", "-send"); err != nil || len(s.fake.sent) != sent {
		t.Errorf("a second time: %v", err)
	}
}

func TestARefundLeavesTheRestAlone(t *testing.T) {
	s, file := newer(t, true)
	buffer, _ := bufferAddress(s.authority, file)
	theirs := append(append([]byte{1, 0, 0, 0, 1}, make([]byte, 32)...), file...)
	s.fake.accounts[buffer] = &fakeAccount{5, loader, theirs}
	sent := len(s.fake.sent)
	if err := s.run("refund", "-send"); err != nil || len(s.fake.sent) != sent {
		t.Errorf("someone else's buffer: %v", err)
	}
	code, _ := codeAddress(s.program)
	if err := s.run("refund", "-send", "-buffer", code.String()); err == nil || len(s.fake.sent) != sent {
		t.Errorf("the program itself: %v", err)
	}
	other := solana.PublicKey{5}
	s.fake.accounts[other] = &fakeAccount{5, loader, append(append([]byte{1, 0, 0, 0, 1}, s.authority[:]...), 1)}
	if err := s.run("refund", "-send", "-buffer", other.String()); err != nil || s.fake.accounts[other] != nil {
		t.Errorf("a buffer by its address: %v", err)
	}
}

// Nothing may be uploaded when one of these is wrong.
func TestTheUpgradeStopsBeforeItCostsAnything(t *testing.T) {
	for name, c := range map[string]struct {
		change func(s *stage)
		says   string
	}{
		"too little SOL": {func(s *stage) { s.fake.accounts[s.authority].lamports = laterSteps + rent(4500) }, "send it"},
		"a server that can't read moves": {func(s *stage) {
			s.answers["/api/ram"].body = `{"supply":"0"}`
		}, "/api/ram"},
		"moves that are on already": {func(s *stage) { s.answers["/api/ram"].body = `{"moves":true}` }, "turn them off"},
		"no server":                 {func(s *stage) { s.answers["/api/ram"].status = 502 }, "/api/ram"},
		"a changed file": {func(s *stage) {
			_ = os.WriteFile(filepath.Join(s.flags["repo"], "README.md"), []byte("x"), 0o644)
		}, "README.md"},
		"another id in the application": {func(s *stage) {
			_ = os.WriteFile(filepath.Join(s.flags["app"], "a/chain.go"), []byte(testProgram), 0o644)
		}, "application"},
		"another authority": {func(s *stage) { s.code().data[13]++ }, "can upgrade it"},
		"no authority":      {func(s *stage) { s.code().data[12] = 0 }, "upgrade it"},
		"no program":        {func(s *stage) { delete(s.fake.accounts, s.program) }, "deploy step"},
		"a closed program": {func(s *stage) {
			code, _ := codeAddress(s.program)
			delete(s.fake.accounts, code)
		}, "closed"},
		"no build": {func(s *stage) { _ = os.RemoveAll(filepath.Join(s.flags["repo"], "target")) }, "build"},
	} {
		s, _ := newer(t, true)
		c.change(s)
		sent := len(s.fake.sent)
		err := s.run("upgrade", "-send")
		if err == nil || !strings.Contains(err.Error(), c.says) || len(s.fake.sent) != sent {
			t.Errorf("%s: %v, %d sent", name, err, len(s.fake.sent)-sent)
		}
	}
}

// oneOld is a site with several servers, of which one is older.
type oneOld struct{ asked *int }

func (o oneOld) RoundTrip(r *http.Request) (*http.Response, error) {
	*o.asked++
	body := `{"moves":false}`
	if *o.asked%3 == 0 {
		body = `{"supply":"0"}`
	}
	return &http.Response{StatusCode: 200, Header: http.Header{}, Body: io.NopCloser(strings.NewReader(body)), Request: r}, nil
}

func TestOneOldServerIsEnoughToStop(t *testing.T) {
	s := site{client: &http.Client{Transport: oneOld{new(int)}}, project: project{ramURI: home + "/ram.json"}}
	if err := s.readsMoves(ctx); err == nil || !strings.Contains(err.Error(), "every replica") {
		t.Error(err)
	}
}
