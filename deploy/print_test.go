package main

import (
	"fmt"
	"strings"
)

// sprintNumbers writes bytes as a key file does.
func sprintNumbers(b []byte) string {
	return strings.ReplaceAll(fmt.Sprint(b), " ", ",")
}
