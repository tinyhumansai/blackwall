package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gagliardetto/solana-go"
)

func keyFile(t *testing.T, text string, mode os.FileMode) string {
	t.Helper()
	p := filepath.Join(t.TempDir(), "key.json")
	if err := os.WriteFile(p, []byte(text), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(p, mode); err != nil {
		t.Fatal(err)
	}
	return p
}

func TestAFileThatOthersCanReadIsRefused(t *testing.T) {
	for mode, works := range map[os.FileMode]bool{0o600: true, 0o400: true, 0o640: false, 0o604: false, 0o644: false, 0o610: false} {
		if _, err := readPrivate(keyFile(t, "x", mode)); (err == nil) != works {
			t.Errorf("%o: %v", mode, err)
		}
	}
	link := filepath.Join(t.TempDir(), "link")
	if err := os.Symlink(keyFile(t, "x", 0o644), link); err != nil {
		t.Fatal(err)
	}
	if _, err := readPrivate(link); err == nil {
		t.Error("a link hides the mode of the file")
	}
}

func TestAKeyIsNeverInTheError(t *testing.T) {
	key, _ := solana.NewRandomPrivateKey()
	good := sprintNumbers(key)
	numbers := strings.Trim(good, "[]")
	got, err := readKey(keyFile(t, good, 0o600))
	if err != nil || !bytes.Equal(got, key) {
		t.Fatal(err)
	}
	other := []byte(key)
	other[63]++
	for _, bad := range []string{key.String(), good + "x", "[1,2,3]", good[:len(good)-6] + "]", sprintNumbers(other)} {
		_, err := readKey(keyFile(t, bad, 0o600))
		if err == nil {
			t.Fatal("no error")
		}
		if strings.Contains(err.Error(), key.String()) || strings.Contains(err.Error(), numbers[:12]) {
			t.Errorf("leaks: %v", err)
		}
	}
}

func TestOnlyTheTypedAddressConfirms(t *testing.T) {
	program := solana.MustPublicKeyFromBase58(testProgram)
	var out bytes.Buffer
	ask := func(typed string) error { return typeAddress(strings.NewReader(typed), &out, "localnet", program) }
	for _, typed := range []string{testProgram + "\n", testProgram, "  " + testProgram + " \n"} {
		if err := ask(typed); err != nil {
			t.Errorf("%q: %v", typed, err)
		}
	}
	for _, typed := range []string{"", "\n", "yes\n", testMint + "\n", testProgram[:43] + "\n", strings.ToLower(testProgram) + "\n", "x" + testProgram} {
		if err := ask(typed); err == nil {
			t.Errorf("%q confirms", typed)
		}
	}
	if !strings.Contains(out.String(), testProgram) {
		t.Error("it doesn't say what to type")
	}
	if !strings.Contains(out.String(), "localnet") || strings.Contains(out.String(), "mainnet") {
		t.Error("it doesn't say where it sends")
	}
}
