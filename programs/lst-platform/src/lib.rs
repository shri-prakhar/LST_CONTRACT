use anchor_lang::prelude::*;
use anchor_spl::token_interface::{Mint, TokenAccount, TokenInterface , MintTo , mint_to , Burn , burn};

declare_id!("D3tv56yaM9BoMq8AsPweP1swhf5gFundtvKdGeBEAezk");

#[program]
pub mod lst_platform {
    use anchor_lang::system_program::{Transfer, transfer};


    use super::*;

    pub fn initialiseglobalstate(ctx: Context<InitialiseGlobalState> , cooldown_period : i64) -> Result<()> {
        let state = &mut ctx.accounts.globalstate;
        state.admin = ctx.accounts.admin.key();
        state.total_staked_sol = 0;
        state.total_psol_supply = 0;
        state.exchange_rate = 1_000_000_000;
        state.cooldown_period =cooldown_period;
        Ok(())
    }
    pub fn stakesol(ctx: Context<StakeSol> ,  amount:u64) -> Result<()> {
        require!(amount > 0 , LstError::InvalidAmount);
        let user = &mut ctx.accounts.userstake;
        user.owner = ctx.accounts.user.key();
        let state = &mut ctx.accounts.globalstate;
        let vault_bump = ctx.bumps.vault;

        let cpi_ctx = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            Transfer{
                from:ctx.accounts.user.to_account_info(),
                to:ctx.accounts.vault.to_account_info()
            }
        );
        transfer(cpi_ctx, amount)?;

        let mint_amount = (amount as u128).
        checked_mul(1_000_000_000).ok_or(LstError::Overflow)?
        .checked_div(state.exchange_rate as u128).ok_or(LstError::Overflow)? as u64;

        let seeds:&[&[u8]] = &[b"vault" ,&[vault_bump]];
        let signers: &[&[&[u8]]] = &[&seeds[..]];

        let mint_ctx = CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            MintTo{
                mint:ctx.accounts.psol_minted.to_account_info(),
                to: ctx.accounts.user_psol_account.to_account_info(),
                authority:ctx.accounts.vault.to_account_info()
            }, 
            signers
        );
        mint_to(mint_ctx, mint_amount)?;

        user.staked_sol = user.staked_sol.checked_add(amount).ok_or(LstError::Overflow)?;
        state.total_psol_supply = state.total_psol_supply.checked_add(mint_amount).ok_or(LstError::Overflow)?;
        state.total_staked_sol = state.total_staked_sol.checked_add(amount).ok_or(LstError::Overflow)?;
        user.cooldown_start = 0;
        user.pending_unstake = 0;

        emit!(StakeEvent{
            user:user.key(),
            sol_amount:amount,
            psol_minted:mint_amount
        });


        Ok(())
    }
    pub fn requestunstake(ctx: Context<RequestUnStake> , psol_amount:u64) -> Result<()> {
        require!(psol_amount > 0 , LstError::InvalidAmount);

        let user = &mut ctx.accounts.userstake;
        let state = &mut ctx.accounts.globalstate;

        require!(user.staked_sol > 0 , LstError::NoStake);

        user.pending_unstake = psol_amount;
        user.cooldown_start = Clock::get()?.unix_timestamp;

        emit!(UnstakeRequestedevent{
            user:user.key(),
            psol_amount,
            unloack_time:user.cooldown_start + state.cooldown_period,
        });
        Ok(())
    }
    pub fn claimunstake(ctx: Context<ClaimUnstaked>) -> Result<()> {
        let user = &mut ctx.accounts.userstake;
        let state= &mut ctx.accounts.globalstate;
        let now = Clock::get()?.unix_timestamp;

        require!(user.pending_unstake > 0 ,LstError::NothingToClaim);
        require!(now > user.cooldown_start + state.cooldown_period , LstError::CooldownNotFinished);

        let sol_amount = (user.pending_unstake as u128)
        .checked_mul(state.exchange_rate as u128).ok_or(LstError::Overflow)?
        .checked_div(1_000_000_000).ok_or(LstError::InvalidAmount)? as u64;

        
        let burn_ctx = CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Burn{
                mint:ctx.accounts.psol_mint.to_account_info(),
                from: ctx.accounts.user_psol_account.to_account_info(),
                authority: ctx.accounts.user.to_account_info()
            });
        burn(burn_ctx, user.pending_unstake)?;

        let vault_lamports = **ctx.accounts.vault.to_account_info().lamports.borrow();
        require!(vault_lamports >= sol_amount , LstError::VaultInsufficient);
        
        let vault_bump = ctx.bumps.vault;
        let seeds:&[&[u8]] = &[b"vault" ,&[vault_bump]];
        let signers: &[&[&[u8]]] = &[&seeds[..]];

        let cpi_ctx = CpiContext::new_with_signer(
            ctx.accounts.system_program.to_account_info(),
            Transfer{
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.user.to_account_info(),
            }, 
            signers
        );
        transfer(cpi_ctx, sol_amount)?;

        state.total_staked_sol = state.total_staked_sol.checked_sub(sol_amount).ok_or(LstError::Overflow)?;
        state.total_psol_supply = state.total_psol_supply.checked_sub(user.pending_unstake).ok_or(LstError::Overflow)?;

        emit!(ClaimUnstakedEvent{
            user:user.key(),
            sol_amount,
        });

        user.pending_unstake = 0;
        user.cooldown_start = 0;
        Ok(())
    }

    pub fn updateyield(ctx: Context<UpdateYield> , new_reward:u64) -> Result<()>{

        let state =&mut ctx.accounts.globalstate;

        require!(new_reward > 0 , LstError::InvalidAmount);

        state.total_staked_sol = state.total_staked_sol.checked_add(new_reward).ok_or(LstError::Overflow)?;
        
        if state.total_psol_supply  == 0 {
            return err!(LstError::NoStake);
        }

        let new_rate = (state.total_staked_sol as u128)
        .checked_mul(1_000_000_000).ok_or(LstError::Overflow)?
        .checked_div(state.total_psol_supply as u128).ok_or(LstError::Overflow)? as u64;

        state.exchange_rate = new_rate;

        emit!(YieldUpdateEvent{
            admin: ctx.accounts.admin.key(),
            new_exchange_rate: new_rate,
            total_staked_sol:state.total_staked_sol
        });

        Ok(())
    }

    
}

#[account]

pub struct GlobalState{
    pub admin : Pubkey,
    pub total_staked_sol: u64,
    pub total_psol_supply: u64,
    pub exchange_rate :u64,
    pub cooldown_period: i64,
}

impl GlobalState {
    pub const LEN : usize =  32 + 8 + 8 + 8 + 8;
}

#[account]

pub struct  UserState{
    pub owner : Pubkey,
    pub staked_sol : u64 ,
    pub pending_unstake : u64,
    pub cooldown_start : i64,
}

impl UserState{
    pub const LEN : usize =  32 + 8 + 8 + 8;
}

#[derive(Accounts)]
pub struct InitialiseGlobalState<'info>{

    #[account(
        init,
        payer = admin,
        space = 8 + GlobalState::LEN,
        seeds = [b"globalState"],
        bump
    )]
    pub globalstate: Account<'info , GlobalState>,

    #[account(
        mut,
        seeds = [b"vault"],
        bump
    )]

    pub vault: SystemAccount<'info>,

    #[account(
        init,
        payer = admin , 
        mint::decimals = 9,
        mint::authority = vault 
    )]

    pub psol_mint : InterfaceAccount<'info , Mint>, 


    #[account(mut)]
    pub admin : Signer<'info>,
    pub system_program : Program<'info , System>,
    pub token_program : Interface<'info , TokenInterface>,
    pub rent : Sysvar<'info , Rent>

}

#[derive(Accounts)]

pub struct  StakeSol<'info>{
    #[account(mut)]
    pub user: Signer<'info>,

    #[account(mut , seeds = [b"globalState" ] , bump )]
    pub globalstate: Account<'info , GlobalState>,

    #[account(mut , seeds = [b"vault"] , bump)]
    pub vault: SystemAccount<'info>,

    #[account(mut)]
    pub psol_minted: InterfaceAccount<'info , Mint>,

    #[account(
        init,
        payer= user ,
        space = 8 + UserState::LEN,
        seeds = [b"user" , user.key().as_ref()],
        bump
    )]
    pub userstake: Account<'info , UserState>,

    #[account(mut)]
    pub user_psol_account : InterfaceAccount<'info , TokenAccount>,

    pub system_program : Program<'info , System>,
    pub token_program : Interface<'info , TokenInterface>,
    pub rent : Sysvar<'info , Rent>,

} 

#[derive(Accounts)]

pub struct RequestUnStake<'info>{
    #[account(mut)]
    pub user : Signer<'info>,
    #[account(mut ,  seeds = [b"globalState"] , bump)]
    pub globalstate : Account<'info , GlobalState>,

    #[account(mut , seeds = [b"user" , user.key().as_ref()] , bump)]
    pub userstake: Account<'info , UserState>,
}

#[derive(Accounts)]

pub struct ClaimUnstaked<'info>{
    #[account(mut)]
    pub user: Signer<'info>,
    #[account(mut , seeds = [b"user" , user.key().as_ref()] , bump )]
    pub userstake: Account<'info , UserState>,
    #[account(mut , seeds=[b"globalState"], bump)]
    pub globalstate: Account<'info , GlobalState>,
    #[account(mut , seeds = [b"vault"], bump )]
    pub vault : SystemAccount<'info>,
    #[account(mut)]
    pub psol_mint: InterfaceAccount<'info   , Mint>,
    #[account(mut)]
    pub user_psol_account: InterfaceAccount<'info , TokenAccount>,
    pub system_program: Program<'info , System>,
    pub token_program: Interface<'info , TokenInterface>
} 

#[derive(Accounts)]

pub struct  UpdateYield<'info>{
    #[account(mut , seeds = [b"globalState"] , bump)]
    pub globalstate: Account<'info , GlobalState>,
    #[account(mut , seeds = [b"vault"] , bump)]
    pub vault: SystemAccount<'info>,
    #[account(mut)]
    pub admin : Signer<'info>,
}
#[event]
pub struct StakeEvent{
    pub user:Pubkey,
    pub sol_amount: u64 ,
    pub psol_minted : u64,
}

#[event]
pub struct UnstakeRequestedevent{
    pub user:Pubkey,
    pub psol_amount : u64 ,
    pub unloack_time : i64,
}

#[event]

pub struct ClaimUnstakedEvent{
    pub  user: Pubkey,
    pub sol_amount:u64,
}

#[event]
pub struct  YieldUpdateEvent{
    pub admin: Pubkey,
    pub new_exchange_rate: u64,
    pub total_staked_sol : u64
}

#[error_code]

pub enum LstError{
    #[msg("Invalid Amount")]
    InvalidAmount,
    #[msg("Overflow")]
    Overflow,
    #[msg("you don't have active stake")]
    NoStake,
    #[msg("Noting to Claim")]
    NothingToClaim,
    #[msg("Cool down period hasn't finished")]
    CooldownNotFinished,
    #[msg("Insufficient balance")]
    VaultInsufficient

}