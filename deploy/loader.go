package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"errors"

	"github.com/gagliardetto/solana-go"
)

// loader is the program that runs upgradeable programs.
var loader = solana.BPFLoaderUpgradeableProgramID

const (
	// bufferHeader is what comes before the code in a buffer: state and authority.
	bufferHeader = 4 + 1 + 32
	// codeHeader is the same for a program's code: state, slot and authority.
	codeHeader = 4 + 8 + 1 + 32
	// programSize is a program's own account: state and the address of its code.
	programSize = 4 + 32
)

// bufferSeed names the buffer for a file. With the authority it gives the buffer's address,
// so a later run finds what an earlier one wrote, and there is no key to lose.
func bufferSeed(file []byte) string {
	sum := sha256.Sum256(file)
	return hex.EncodeToString(sum[:16])
}

func bufferAddress(authority solana.PublicKey, file []byte) (solana.PublicKey, error) {
	return solana.CreateWithSeed(authority, bufferSeed(file), loader)
}

// codeAddress is where the loader keeps the code of a program.
func codeAddress(program solana.PublicKey) (solana.PublicKey, error) {
	address, _, err := solana.FindProgramAddress([][]byte{program[:]}, loader)
	return address, err
}

func loaderInstruction(number uint32, data []byte, accounts ...*solana.AccountMeta) solana.Instruction {
	return solana.NewInstruction(loader, accounts, append(binary.LittleEndian.AppendUint32(nil, number), data...))
}

func initializeBuffer(buffer, authority solana.PublicKey) solana.Instruction {
	return loaderInstruction(0, nil, solana.Meta(buffer).WRITE(), solana.Meta(authority))
}

func writeBuffer(buffer, authority solana.PublicKey, offset int, part []byte) solana.Instruction {
	data := binary.LittleEndian.AppendUint32(nil, uint32(offset))
	data = binary.LittleEndian.AppendUint64(data, uint64(len(part)))
	return loaderInstruction(1, append(data, part...), solana.Meta(buffer).WRITE(), solana.Meta(authority).SIGNER())
}

// deployBuffer turns a buffer into a program. The buffer's SOL goes back to the payer.
func deployBuffer(payer, code, program, buffer solana.PublicKey, size int) solana.Instruction {
	return loaderInstruction(2, binary.LittleEndian.AppendUint64(nil, uint64(size)),
		solana.Meta(payer).WRITE().SIGNER(),
		solana.Meta(code).WRITE(),
		solana.Meta(program).WRITE(),
		solana.Meta(buffer).WRITE(),
		solana.Meta(solana.SysVarRentPubkey),
		solana.Meta(solana.SysVarClockPubkey),
		solana.Meta(solana.SystemProgramID),
		solana.Meta(payer).SIGNER(),
	)
}

// extendProgram makes the account of the code longer. Anyone may pay for that. It takes effect like a
// deployment: nobody can call the program for the rest of the slot.
func extendProgram(code, program, payer solana.PublicKey, more uint32) solana.Instruction {
	return loaderInstruction(6, binary.LittleEndian.AppendUint32(nil, more),
		solana.Meta(code).WRITE(),
		solana.Meta(program).WRITE(),
		solana.Meta(solana.SystemProgramID),
		solana.Meta(payer).WRITE().SIGNER(),
	)
}

// upgradeProgram puts the code of a buffer in the place of a program's. The SOL that is left over goes
// back to the authority. The program's address and its accounts stay as they are.
func upgradeProgram(code, program, buffer, authority solana.PublicKey) solana.Instruction {
	return loaderInstruction(3, nil,
		solana.Meta(code).WRITE(),
		solana.Meta(program).WRITE(),
		solana.Meta(buffer).WRITE(),
		solana.Meta(authority).WRITE(),
		solana.Meta(solana.SysVarRentPubkey),
		solana.Meta(solana.SysVarClockPubkey),
		solana.Meta(authority).SIGNER(),
	)
}

// closeBuffer deletes a buffer and pays its SOL to the authority.
func closeBuffer(buffer, authority solana.PublicKey) solana.Instruction {
	return loaderInstruction(5, nil,
		solana.Meta(buffer).WRITE(),
		solana.Meta(authority).WRITE(),
		solana.Meta(authority).SIGNER(),
	)
}

// closeProgram deletes a program's code for ever and pays its SOL to the authority.
func closeProgram(code, authority, program solana.PublicKey) solana.Instruction {
	return loaderInstruction(5, nil,
		solana.Meta(code).WRITE(),
		solana.Meta(authority).WRITE(),
		solana.Meta(authority).SIGNER(),
		solana.Meta(program).WRITE(),
	)
}

// bufferCode returns the code in a buffer that is ours to write.
func bufferCode(data []byte, authority solana.PublicKey, size int) ([]byte, error) {
	header := append([]byte{1, 0, 0, 0, 1}, authority[:]...)
	if len(data) != bufferHeader+size || !bytes.Equal(data[:bufferHeader], header) {
		return nil, errors.New("this is not our buffer for this file")
	}
	return data[bufferHeader:], nil
}

// programCode returns the code of a program and who can upgrade it, if anyone.
func programCode(data []byte) (code []byte, authority solana.PublicKey, err error) {
	if len(data) < codeHeader || binary.LittleEndian.Uint32(data) != 3 || data[12] > 1 {
		return nil, authority, errors.New("this is not the code of a program")
	}
	if data[12] == 1 {
		authority = solana.PublicKeyFromBytes(data[13:codeHeader])
	}
	return data[codeHeader:], authority, nil
}
