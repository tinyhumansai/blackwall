package main

import "testing"

// The repository this tool is in must agree with itself.
func TestThisRepositoryNamesOneProgram(t *testing.T) {
	p, err := readProject("..")
	if err != nil {
		t.Fatal(err)
	}
	if err := p.checkIds("..", ""); err != nil {
		t.Error(err)
	}
}
