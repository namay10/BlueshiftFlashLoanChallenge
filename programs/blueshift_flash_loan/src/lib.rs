use anchor_lang::prelude::*;
use anchor_lang::{
    solana_program::sysvar::instructions::{
        load_current_index_checked, load_instruction_at_checked, ID as INSTRUCTIONS_SYSVAR_ID,
    },
    Discriminator,
};
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{transfer, Mint, Token, TokenAccount, Transfer},
};
declare_id!("22222222222222222222222222222222222222222222");

#[program]
pub mod blueshift_flash_loan {
    use super::*;

    pub fn borrow(ctx: Context<Loan>, borrow_amount: u64) -> Result<()> {
        require!(borrow_amount > 0, ProtocolError::InvalidAmount);
        let seeds = &[b"protocol".as_ref(), &[ctx.bumps.protocol_pda]];
        let signers_seeds = &[&seeds[..]];
        transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.protocol_ata.to_account_info(),
                    to: ctx.accounts.borrower_ata.to_account_info(),
                    authority: ctx.accounts.protocol_pda.to_account_info(),
                },
                signers_seeds,
            ),
            borrow_amount,
        )?;
        let ixs = ctx.accounts.instructions.to_account_info();
        let current_index =
            load_current_index_checked(&ctx.accounts.instructions.to_account_info())?;
        require_eq!(current_index, 0, ProtocolError::InvalidIx);
        let instruction_sysvar = ixs.try_borrow_data()?;
        let len = u16::from_le_bytes(instruction_sysvar[0..2].try_into().unwrap());
        if let Ok(repay_ix) = load_instruction_at_checked(len as usize - 1, &ixs) {
            require_keys_eq!(repay_ix.program_id, ID, ProtocolError::InvalidProgram);
            require!(
                repay_ix.data[0..8].eq(instruction::Repay::DISCRIMINATOR),
                ProtocolError::InvalidIx
            );

            require_keys_eq!(
                repay_ix
                    .accounts
                    .get(3)
                    .ok_or(ProtocolError::InvalidBorrowerAta)?
                    .pubkey,
                ctx.accounts.borrower_ata.key(),
                ProtocolError::InvalidBorrowerAta
            );
            require_keys_eq!(
                repay_ix
                    .accounts
                    .get(4)
                    .ok_or(ProtocolError::InvalidProtocolAta)?
                    .pubkey,
                ctx.accounts.protocol_ata.key(),
                ProtocolError::InvalidProtocolAta
            );
        } else {
            return Err(ProtocolError::MissingRepayIx.into());
        }

        Ok(())
    }

    pub fn repay(ctx: Context<Loan>) -> Result<()> {
        let ix = ctx.accounts.instructions.to_account_info();
        let mut borrowed_amount: u64;
        if let Ok(borrow_ix) = load_instruction_at_checked(0, &ix) {
            let mut borrowed_data = [0u8; 8];
            borrowed_data.copy_from_slice(&borrow_ix.data[8..16]);
            borrowed_amount = u64::from_le_bytes(borrowed_data);
        } else {
            return Err(ProtocolError::MissingBorrowIx.into());
        }
        let fee = (borrowed_amount as u128)
            .checked_mul(500)
            .unwrap()
            .checked_div(10_000)
            .ok_or(ProtocolError::Overflow)? as u64;
        borrowed_amount = borrowed_amount
            .checked_add(fee)
            .ok_or(ProtocolError::Overflow)?;
        transfer(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.borrower_ata.to_account_info(),
                    to: ctx.accounts.protocol_ata.to_account_info(),
                    authority: ctx.accounts.borrower.to_account_info(),
                },
            ),
            borrowed_amount,
        )?;

        Ok(())
    }
}

#[derive(Accounts)]
pub struct Loan<'a> {
    #[account(mut)]
    pub borrower: Signer<'a>,
    #[account(
   seeds=[b"protocol".as_ref()],
   bump,
  )]
    pub protocol_pda: SystemAccount<'a>,
    pub mint: Account<'a, Mint>,
    #[account(
    init_if_needed,
    payer=borrower,
    associated_token::mint=mint,
    associated_token::authority=borrower,
  )]
    pub borrower_ata: Account<'a, TokenAccount>,
    #[account(
    mut,
    associated_token::mint=mint,
    associated_token::authority=protocol_pda,
  )]
    pub protocol_ata: Account<'a, TokenAccount>,
    #[account(address=INSTRUCTIONS_SYSVAR_ID)]
    ///CHECK: InstructionsSysvar Account
    instructions: UncheckedAccount<'a>,
    pub token_program: Program<'a, Token>,
    pub associated_token_program: Program<'a, AssociatedToken>,
    pub system_program: Program<'a, System>,
}

#[error_code]
pub enum ProtocolError {
    #[msg("Invalid instruction")]
    InvalidIx,
    #[msg("Invalid instruction index")]
    InvalidInstructionIndex,
    #[msg("Invalid amount")]
    InvalidAmount,
    #[msg("Not enough funds")]
    NotEnoughFunds,
    #[msg("Program Mismatch")]
    ProgramMismatch,
    #[msg("Invalid program")]
    InvalidProgram,
    #[msg("Invalid borrower ATA")]
    InvalidBorrowerAta,
    #[msg("Invalid protocol ATA")]
    InvalidProtocolAta,
    #[msg("Missing repay instruction")]
    MissingRepayIx,
    #[msg("Missing borrow instruction")]
    MissingBorrowIx,
    #[msg("Overflow")]
    Overflow,
}
