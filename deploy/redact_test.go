package main

import (
	"bytes"
	"strings"
	"testing"
)

func TestNoPartOfTheAddressIsShown(t *testing.T) {
	for _, endpoint := range []string{
		"https://mainnet.example-rpc.com/?api-key=0a1b2c3d-4e5f-6789",
		"https://quick-name.example.pro/9f8e7d6c5b4a39281706/",
		"https://user:pass-word-1@rpc.example.com/v2/abcdefghijkl",
		"https://rpc.example.com/?token=a%2Fb%2Bc%3Dsecret",
	} {
		s := newSecret(endpoint)
		for _, text := range []string{
			`Post "` + endpoint + `": connection refused`,
			"lookup mainnet.example-rpc.com quick-name.example.pro rpc.example.com: no such host",
			"key 0a1b2c3d-4e5f-6789 is over its limit",
			"/9f8e7d6c5b4a39281706/ not found, abcdefghijkl neither",
			"pass-word-1 user:pass-word-1",
			"a%2Fb%2Bc%3Dsecret or a/b+c=secret",
		} {
			got := s.hide(text)
			for _, part := range []string{
				"0a1b2c3d-4e5f-6789", "9f8e7d6c5b4a39281706", "pass-word-1", "abcdefghijkl",
				"a%2Fb%2Bc%3Dsecret", "a/b+c=secret",
			} {
				if strings.Contains(endpoint, part) && strings.Contains(got, part) {
					t.Errorf("%s leaks in %q", part, got)
				}
			}
		}
		if got := s.hide(endpoint); got != "<rpc>" {
			t.Errorf("%q is shown as %q", endpoint, got)
		}
	}
}

func TestOrdinaryTextStays(t *testing.T) {
	s := newSecret("https://rpc.example.com/v2/0a1b2c3d4e5f")
	const text = "v2 of the program, sent to https://blackwall.fund/ram.json"
	if got := s.hide(text); got != text {
		t.Errorf("changed to %q", got)
	}
}

func TestTheWriterHidesWhatIsSplitOverWrites(t *testing.T) {
	var out bytes.Buffer
	w := newSecret("https://rpc.example.com/?api-key=0a1b2c3d4e5f").writer(&out)
	for _, part := range []string{"before 0a1b2c", "3d4e5f after\n", "unfinished"} {
		if n, err := w.Write([]byte(part)); err != nil || n != len(part) {
			t.Fatal(n, err)
		}
	}
	if got := out.String(); got != "before <rpc> after\n" {
		t.Errorf("wrote %q", got)
	}
	w.(interface{ Flush() }).Flush()
	if got := out.String(); got != "before <rpc> after\nunfinished" {
		t.Errorf("wrote %q", got)
	}
}
