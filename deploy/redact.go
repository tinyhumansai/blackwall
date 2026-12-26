package main

import (
	"bytes"
	"cmp"
	"io"
	"net/url"
	"slices"
	"strings"
	"sync"
)

// minSecret is the shortest part of an address that can be a key. Shorter ones, such as
// "v2", are part of ordinary text.
const minSecret = 6

// secret is an RPC address and every part of it that could be, or give away, its key.
type secret struct{ parts []string }

func newSecret(endpoint string) secret {
	parts := []string{endpoint}
	if u, err := url.Parse(endpoint); err == nil {
		parts = append(parts, u.Host, u.Hostname(), u.RequestURI(), u.RawQuery)
		if password, set := u.User.Password(); set {
			parts = append(parts, password, u.User.String())
		}
		parts = append(parts, strings.Split(u.Path, "/")...)
		parts = append(parts, strings.Split(u.EscapedPath(), "/")...)
		for _, pair := range strings.Split(u.RawQuery, "&") {
			_, value, _ := strings.Cut(pair, "=")
			parts = append(parts, value)
		}
		for _, values := range u.Query() {
			parts = append(parts, values...)
		}
	}
	parts = slices.DeleteFunc(parts, func(p string) bool { return len(p) < minSecret })
	// The longest first: a short one would leave the rest of a longer one behind.
	slices.SortFunc(parts, func(a, b string) int { return cmp.Compare(len(b), len(a)) })
	return secret{parts}
}

func (s secret) hide(text string) string {
	for _, part := range s.parts {
		text = strings.ReplaceAll(text, part, "<rpc>")
	}
	return text
}

// writer hides the secret in all that goes to w. It holds back a line until it ends, as
// the secret could be split over two writes.
func (s secret) writer(w io.Writer) io.Writer { return &hiding{secret: s, to: w} }

type hiding struct {
	secret secret
	to     io.Writer
	mu     sync.Mutex
	line   []byte
}

func (h *hiding) Write(p []byte) (int, error) {
	h.mu.Lock()
	defer h.mu.Unlock()
	h.line = append(h.line, p...)
	end := bytes.LastIndexByte(h.line, '\n') + 1
	if end == 0 {
		return len(p), nil
	}
	_, err := io.WriteString(h.to, h.secret.hide(string(h.line[:end])))
	h.line = append(h.line[:0], h.line[end:]...)
	return len(p), err
}

// Flush writes a last line that has no end, such as a question.
func (h *hiding) Flush() {
	h.mu.Lock()
	defer h.mu.Unlock()
	_, _ = io.WriteString(h.to, h.secret.hide(string(h.line)))
	h.line = h.line[:0]
}
