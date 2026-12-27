package main

import (
	"bufio"
	"bytes"
	"crypto/ed25519"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"strings"

	"github.com/gagliardetto/solana-go"
)

// readPrivate reads a file with a secret in it, if only its owner can.
func readPrivate(path string) ([]byte, error) {
	info, err := os.Stat(path)
	if err != nil {
		return nil, err
	}
	if info.Mode().Perm()&0o077 != 0 {
		return nil, fmt.Errorf("others can read %s: chmod 600 it", path)
	}
	return os.ReadFile(path)
}

// readKey reads a keypair as the Solana tools write it. Its errors say nothing of what is in the
// file.
func readKey(path string) (solana.PrivateKey, error) {
	raw, err := readPrivate(path)
	if err != nil {
		return nil, err
	}
	// Not into bytes: JSON has those as text.
	var numbers []uint16
	if json.Unmarshal(raw, &numbers) != nil || len(numbers) != ed25519.PrivateKeySize {
		return nil, fmt.Errorf("%s isn't a keypair file", path)
	}
	key := make([]byte, 0, len(numbers))
	for _, n := range numbers {
		key = append(key, byte(n))
	}
	if !bytes.Equal(ed25519.NewKeyFromSeed(key[:ed25519.SeedSize]), key) {
		return nil, fmt.Errorf("the two halves of %s don't belong together", path)
	}
	return key, nil
}

// typeAddress makes a person type the program's address. Nothing is sent without that.
func typeAddress(in io.Reader, out io.Writer, cluster string, program solana.PublicKey) error {
	return typeWord(in, out, fmt.Sprintf("This sends to %s, for %s\nType that address to go on", cluster, program), program.String())
}

// typeWord makes a person type exactly this.
func typeWord(in io.Reader, out io.Writer, question, word string) error {
	fmt.Fprintf(out, "%s: ", question)
	if f, ok := out.(interface{ Flush() }); ok {
		f.Flush()
	}
	line, err := bufio.NewReader(in).ReadString('\n')
	if err != nil && !errors.Is(err, io.EOF) {
		return err
	}
	if strings.TrimSpace(line) != word {
		return errors.New("that isn't it: nothing was sent")
	}
	return nil
}
